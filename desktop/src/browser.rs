use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationOptions, NSWorkspace};
use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect,
    CGSize, CFURL,
};
use objc2_core_graphics::{
    kCGWindowBounds, kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerPID, CGRectIntersection,
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::{NSString, NSURL};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::c_void,
    ptr::NonNull,
};
use url::Url;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Browser {
    Chromium,
    Gecko,
    WebKit,
    Registered,
}

impl Browser {
    fn identify(bundle: &str) -> Option<Self> {
        let bundle = bundle.to_ascii_lowercase();
        if [
            "com.google.chrome",
            "org.chromium.chromium",
            "com.brave.browser",
            "com.microsoft.edgemac",
            "com.operasoftware.opera",
            "company.thebrowser.browser",
            "company.thebrowser.dia",
            "net.imput.helium",
        ]
        .iter()
        .any(|id| {
            bundle == *id
                || bundle
                    .strip_prefix(id)
                    .is_some_and(|suffix| suffix.starts_with('.'))
        }) {
            return Some(Self::Chromium);
        }
        match bundle.as_str() {
            "org.mozilla.firefox"
            | "org.mozilla.firefoxdeveloperedition"
            | "org.mozilla.nightly"
            | "app.zen-browser.zen"
            | "io.gitlab.librewolf-community" => Some(Self::Gecko),
            "com.apple.safari"
            | "com.apple.safaritechnologypreview"
            | "com.kagi.kagimacos"
            | "com.duckduckgo.macos.browser" => Some(Self::WebKit),
            _ => None,
        }
    }
}

pub fn authorized() -> bool {
    unsafe { objc2_application_services::AXIsProcessTrusted() }
}

fn prompt_accessibility() -> bool {
    let key = unsafe { objc2_application_services::kAXTrustedCheckOptionPrompt };
    let val: &CFType = CFBoolean::new(true).as_ref();
    let options = CFDictionary::from_slices(&[key], &[val]);
    let raw: &CFDictionary = unsafe { options.cast_unchecked() };
    unsafe { objc2_application_services::AXIsProcessTrustedWithOptions(Some(raw)) }
}

#[tauri::command]
pub fn open_browser_access_settings() -> Result<(), String> {
    if crate::sandbox().is_none() && !authorized() {
        // Ask macOS to register the current running binary copy in Accessibility.
        let _ = prompt_accessibility();
    }
    std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn reset_browser_access() -> Result<bool, String> {
    if crate::sandbox().is_some() {
        return Ok(authorized());
    }
    let bundle_id = std::env::var("NOMORE_BUNDLE_ID")
        .unwrap_or_else(|_| "io.github.rezayov.nomore".into());
    // Scoped strictly to Nomore's own stale TCC Accessibility entry after reinstall.
    let status = std::process::Command::new("/usr/bin/tccutil")
        .args(["reset", "Accessibility", &bundle_id])
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("macOS could not reset Nomore’s Accessibility entry. Remove it manually in System Settings → Accessibility and re-add this copy.".into());
    }
    let trusted = prompt_accessibility();
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
    Ok(trusted)
}

pub fn close_tab(pid: i32, window_frame: CGRect) -> Result<(), String> {
    if !authorized() {
        return Err("Allow Browser Access in Settings to close tabs.".into());
    }
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        if let Some(running) = workspace
            .runningApplications()
            .iter()
            .find(|app| app.processIdentifier() == pid)
        {
            running.activateWithOptions(NSApplicationActivationOptions::empty());
        }
        let app = unsafe { AXUIElement::new_application(pid) };
        let _ = unsafe { app.set_messaging_timeout(0.5) };
        let target_window = elements(&app, "AXWindows", 32)
            .into_iter()
            .find(|win| frame(win).is_some_and(|rect| close_frames(rect, window_frame)))
            .or_else(|| {
                value(&app, "AXFocusedWindow").and_then(|v| v.downcast::<AXUIElement>().ok())
            });
        if let Some(win) = target_window {
            let _ = unsafe {
                win.set_attribute_value(&CFString::from_static_str("AXMain"), CFBoolean::new(true))
            };
            let _ = unsafe { win.perform_action(&CFString::from_static_str("AXRaise")) };
        }
        let item = find_close_tab_menu_item(&app)
            .ok_or_else(|| "Could not find the browser's Close Tab command.".to_owned())?;
        let status = unsafe { item.perform_action(&CFString::from_static_str("AXPress")) };
        if status == AXError::Success {
            Ok(())
        } else {
            Err("The browser did not close the tab.".into())
        }
    })
}

fn find_close_tab_menu_item(app: &AXUIElement) -> Option<CFRetained<AXUIElement>> {
    let menu_bar = value(app, "AXMenuBar")?.downcast::<AXUIElement>().ok()?;
    let mut fallback = None;
    for bar_item in elements(&menu_bar, "AXChildren", 24) {
        for menu in elements(&bar_item, "AXChildren", 4) {
            for item in elements(&menu, "AXChildren", 64) {
                if value(&item, "AXEnabled")
                    .and_then(|v| v.downcast::<CFBoolean>().ok())
                    .is_some_and(|enabled| !enabled.value())
                {
                    continue;
                }
                let is_cmd_w = text(&item, "AXMenuItemCmdChar")
                    .is_some_and(|ch| ch.eq_ignore_ascii_case("w"))
                    && value(&item, "AXMenuItemCmdModifiers")
                        .and_then(|v| v.downcast::<CFNumber>().ok())
                        .and_then(|n| n.as_i32())
                        .unwrap_or(0)
                        == 0;
                if is_cmd_w {
                    return Some(item);
                }
                if fallback.is_none()
                    && text(&item, "AXTitle")
                        .is_some_and(|title| title.eq_ignore_ascii_case("close tab"))
                {
                    fallback = Some(item);
                }
            }
        }
    }
    fallback
}

pub struct BrowserWindow {
    pub id: u32,
    pub pid: i32,
    pub level: i32,
    pub frame: CGRect,
    pub window_frame: CGRect,
    pub host: Option<String>,
    focused: bool,
}

#[derive(Default)]
pub struct BrowserSnapshot {
    pub visible: usize,
    pub windows: Vec<BrowserWindow>,
}

pub fn ordered_overlays(pairs: &[(u32, u32)]) -> usize {
    if pairs.is_empty() {
        return 0;
    }
    let Some(windows) = on_screen_windows() else {
        return 0;
    };
    let order: HashMap<_, _> = windows
        .iter()
        .enumerate()
        .filter_map(|(index, window)| {
            let window = window.downcast_ref::<CFDictionary>()?;
            let fields = unsafe { window.cast_unchecked::<CFString, CFType>() };
            let id = unsigned_window_id(fields)?;
            Some((id, index))
        })
        .collect();
    pairs
        .iter()
        .filter(|(target, cover)| {
            order
                .get(target)
                .zip(order.get(cover))
                .is_some_and(|(target, cover)| cover < target)
        })
        .count()
}

fn on_screen_windows() -> Option<CFRetained<CFArray<CFType>>> {
    let windows = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    )?;
    // The window server returns an array of Core Foundation dictionaries.
    Some(unsafe { CFRetained::cast_unchecked(windows) })
}

fn unsigned_window_id(fields: &CFDictionary<CFString, CFType>) -> Option<u32> {
    u32::try_from(
        fields
            .get(unsafe { kCGWindowNumber })?
            .downcast::<CFNumber>()
            .ok()?
            .as_i64()?,
    )
    .ok()
}

#[derive(Default)]
pub struct BrowserScan {
    prepared: HashSet<i32>,
    registered: Option<HashSet<String>>,
}

impl BrowserScan {
    pub fn snapshot(&mut self) -> BrowserSnapshot {
        autoreleasepool(|_| self.scan())
    }

    fn scan(&mut self) -> BrowserSnapshot {
        let workspace = NSWorkspace::sharedWorkspace();
        // Ask Launch Services which other apps can open web links. This is a local lookup.
        let registered = self.registered.get_or_insert_with(|| {
            let url = NSURL::URLWithString(&NSString::from_str("https://example.invalid/"))
                .expect("valid URL for Launch Services lookup");
            workspace
                .URLsForApplicationsToOpenURL(&url)
                .iter()
                .filter_map(|url| url.path().map(|path| path.to_string()))
                .collect()
        });
        let apps: HashMap<_, _> = workspace
            .runningApplications()
            .iter()
            .filter_map(|app| {
                let browser =
                    Browser::identify(&app.bundleIdentifier()?.to_string()).or_else(|| {
                        let path = app.bundleURL()?.path()?.to_string();
                        registered.contains(&path).then_some(Browser::Registered)
                    })?;
                Some((app.processIdentifier(), browser))
            })
            .collect();
        self.prepared.retain(|pid| apps.contains_key(pid));
        if apps.is_empty() {
            return BrowserSnapshot::default();
        }

        let Some(windows) = on_screen_windows() else {
            return BrowserSnapshot::default();
        };
        let mut visible: HashMap<i32, Vec<WindowFrame>> = HashMap::new();
        for value in windows.iter() {
            let Some(dict) = value.downcast_ref::<CFDictionary>() else {
                continue;
            };
            // These Core Graphics dictionaries use CFString keys and CFType values.
            let dict: &CFDictionary<CFString, CFType> = unsafe { dict.cast_unchecked() };
            if let Some((pid, frame)) = WindowFrame::read(dict) {
                if apps.contains_key(&pid) {
                    visible.entry(pid).or_default().push(frame);
                }
            }
        }

        let visible_count = visible.values().map(Vec::len).sum();
        let mut result = Vec::new();
        for (pid, frames) in visible {
            let browser = apps[&pid];
            let app = unsafe { AXUIElement::new_application(pid) };
            let _ = unsafe { app.set_messaging_timeout(0.10) };
            if browser == Browser::Chromium && self.prepared.insert(pid) {
                let _ = unsafe {
                    app.set_attribute_value(
                        &CFString::from_static_str("AXManualAccessibility"),
                        CFBoolean::new(true),
                    )
                };
            }
            let focused = value(&app, "AXFocusedWindow")
                .and_then(|value| value.downcast::<AXUIElement>().ok());
            let mut windows = elements(&app, "AXWindows", 32);
            if let Some(focused) = &focused {
                windows.retain(|window| window != focused);
                windows.insert(0, focused.clone());
            }
            for window in windows {
                let Some(ax_frame) = frame(&window) else {
                    continue;
                };
                let mut candidates = frames
                    .iter()
                    .filter(|candidate| close_frames(candidate.frame, ax_frame));
                let Some(target) = candidates.next() else {
                    continue;
                };
                if candidates.next().is_some() && focused.as_ref() != Some(&window) {
                    // Only the focused window can be paired with the topmost identical frame.
                    continue;
                }
                let (host, content) = page(&window, ax_frame);
                if let Some(content) = content {
                    result.push(BrowserWindow {
                        id: target.id,
                        pid,
                        level: target.level,
                        frame: content,
                        window_frame: target.frame,
                        host,
                        focused: focused.as_ref() == Some(&window),
                    });
                }
            }
        }
        BrowserSnapshot {
            visible: visible_count,
            windows: result,
        }
    }
}

/// Returns `(targets, eligible)` for daily usage metering.
/// Measures ONLY the frontmost active Mac app bundle ID or, when Accessibility
/// permission is granted, the frontmost supported browser's focused tab host.
/// Never logs URLs, paths, or tab titles.
pub fn frontmost_usage_targets(scan: &mut BrowserScan) -> (Vec<String>, bool) {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let Some(front) = workspace.frontmostApplication() else {
            return (vec![], false);
        };
        let Some(bundle) = front.bundleIdentifier().map(|b| b.to_string()) else {
            return (vec![], false);
        };
        if bundle == "io.github.rezayov.nomore" {
            return (vec![], false);
        }
        let pid = front.processIdentifier();
        let mut targets = vec![format!("app:{bundle}")];
        if authorized() {
            if let Some(host) = scan.snapshot().windows.into_iter()
                .find(|window| window.pid == pid && window.focused)
                .and_then(|window| window.host)
            {
                targets.push(host);
            }
        }
        (targets, true)
    })
}

struct WindowFrame {
    id: u32,
    level: i32,
    frame: CGRect,
}

impl WindowFrame {
    fn read(dict: &CFDictionary<CFString, CFType>) -> Option<(i32, Self)> {
        let number = |key| dict.get(key)?.downcast::<CFNumber>().ok()?.as_i32();
        let (pid, id, level, bounds) = unsafe {
            (
                number(kCGWindowOwnerPID)?,
                unsigned_window_id(dict)?,
                number(kCGWindowLayer)?,
                dict.get(kCGWindowBounds)?.downcast::<CFDictionary>().ok()?,
            )
        };
        let mut frame = CGRect::ZERO;
        if !unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut frame) }
            || area(frame) == 0.0
            || level < 0
        {
            return None;
        }
        Some((pid, Self { id, level, frame }))
    }
}

fn elements(
    element: &AXUIElement,
    name: &'static str,
    limit: usize,
) -> Vec<CFRetained<AXUIElement>> {
    let Some(list) = value(element, name).and_then(|value| value.downcast::<CFArray>().ok()) else {
        return vec![];
    };
    // Accessibility window and child arrays contain Core Foundation objects.
    unsafe { list.cast_unchecked::<CFType>() }
        .iter()
        .take(limit)
        .filter_map(|child| child.downcast::<AXUIElement>().ok())
        .collect()
}

fn value(element: &AXUIElement, key: &'static str) -> Option<CFRetained<CFType>> {
    let mut result = std::ptr::null();
    let status = unsafe {
        element.copy_attribute_value(&CFString::from_static_str(key), NonNull::from(&mut result))
    };
    if status != AXError::Success {
        return None;
    }
    // A successful Copy call gives us one owned reference to the attribute.
    NonNull::new(result.cast_mut()).map(|value| unsafe { CFRetained::from_raw(value) })
}

fn text(element: &AXUIElement, key: &'static str) -> Option<String> {
    Some(
        value(element, key)?
            .downcast::<CFString>()
            .ok()?
            .to_string(),
    )
}

fn frame(element: &AXUIElement) -> Option<CGRect> {
    let position = value(element, "AXPosition")?.downcast::<AXValue>().ok()?;
    let size = value(element, "AXSize")?.downcast::<AXValue>().ok()?;
    let mut origin = CGPoint::ZERO;
    let mut extent = CGSize::ZERO;
    // Both destinations match their requested AXValue type.
    if !unsafe {
        position.value(
            AXValueType::CGPoint,
            NonNull::from(&mut origin).cast::<c_void>(),
        )
    } || !unsafe {
        size.value(
            AXValueType::CGSize,
            NonNull::from(&mut extent).cast::<c_void>(),
        )
    } {
        return None;
    }
    let rect = CGRect::new(origin, extent);
    (area(rect) > 0.0).then_some(rect)
}

fn page(window: &AXUIElement, bounds: CGRect) -> (Option<String>, Option<CGRect>) {
    let mut queue: VecDeque<_> = children(window).into();
    let mut document: Option<(String, Option<CGRect>)> = None;
    let mut document_bounds = None;
    let mut address = None;
    let mut toolbar = None;
    for _ in 0..110 {
        let Some(element) = queue.pop_front() else {
            break;
        };
        let role = text(&element, "AXRole");
        match role.as_deref() {
            Some("AXWebArea" | "AXDocument") => {
                let content = frame(&element)
                    .map(|rect| CGRectIntersection(bounds, rect))
                    .filter(|rect| area(*rect) > 0.0);
                if content
                    .is_some_and(|rect| document_bounds.is_none_or(|old| area(rect) > area(old)))
                {
                    document_bounds = content;
                }
                let url = value(&element, "AXURL").and_then(|value| {
                    value
                        .downcast_ref::<CFURL>()
                        .map(|url| url.string().to_string())
                        .or_else(|| value.downcast_ref::<CFString>().map(ToString::to_string))
                });
                if let Some(url) = url.filter(|url| !url.contains(".top-chrome/")) {
                    if document.as_ref().is_none_or(|(_, old)| {
                        content.map(area).unwrap_or(0.0) > old.map(area).unwrap_or(0.0)
                    }) {
                        document = Some((url, content));
                    }
                }
                continue; // An embedded frame is never the active tab.
            }
            Some("AXTextField" | "AXComboBox") if address.is_none() => {
                let identified = text(&element, "AXIdentifier")
                    .or_else(|| text(&element, "AXDOMIdentifier"))
                    .is_some_and(|id| {
                        matches!(
                            id.to_ascii_lowercase().as_str(),
                            "urlbar-input"
                                | "urlbar"
                                | "omnibox"
                                | "urlfieldinput"
                                | "web_browser_address_and_search_field"
                        )
                    });
                let described = || {
                    text(&element, "AXDescription").is_some_and(|name| {
                        let name = name.to_ascii_lowercase();
                        matches!(
                            name.as_str(),
                            "address and search bar"
                                | "search or enter address"
                                | "address bar"
                                | "smart search field"
                        ) || (name.starts_with("search with ")
                            && name.ends_with(" or enter address"))
                    })
                };
                if (identified || described())
                    && value(&element, "AXFocused")
                        .and_then(|v| v.downcast::<CFBoolean>().ok())
                        .is_some_and(|focused| !focused.value())
                {
                    address = text(&element, "AXValue").and_then(|value| page_host(&value, true));
                }
            }
            Some("AXToolbar") if toolbar.is_none() => toolbar = frame(&element),
            Some(
                "AXButton" | "AXMenuButton" | "AXStaticText" | "AXImage" | "AXMenu" | "AXOutline"
                | "AXTable",
            ) => continue,
            _ => {}
        }
        if queue.len() < 110 {
            queue.extend(children(&element));
        }
    }
    let below_toolbar = || {
        let bar = toolbar?;
        let top = bar.origin.y + bar.size.height;
        let content = CGRect::new(
            CGPoint::new(bounds.origin.x, top),
            CGSize::new(
                bounds.size.width,
                bounds.origin.y + bounds.size.height - top,
            ),
        );
        (top >= bounds.origin.y && area(content) > 0.0).then_some(content)
    };
    if let Some((url, content)) = document {
        (
            page_host(&url, false),
            content.or(document_bounds).or_else(below_toolbar),
        )
    } else {
        (address, document_bounds.or_else(below_toolbar))
    }
}

fn children(element: &AXUIElement) -> Vec<CFRetained<AXUIElement>> {
    let children = elements(element, "AXChildren", 32);
    if children.is_empty() {
        elements(element, "AXVisibleChildren", 32)
    } else {
        children
    }
}

fn page_host(value: &str, address_field: bool) -> Option<String> {
    let url = Url::parse(value)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .or_else(|| {
            (address_field && !value.contains("://") && !value.chars().any(char::is_whitespace))
                .then(|| Url::parse(&format!("https://{value}")).ok())
                .flatten()
        })?;
    let host = url.domain()?.trim_end_matches('.');
    (host.contains('.') && !host.ends_with(".top-chrome")).then(|| host.to_owned())
}

fn area(rect: CGRect) -> f64 {
    let size = rect.size;
    if size.width.is_finite() && size.height.is_finite() && size.width > 0.0 && size.height > 0.0 {
        size.width * size.height
    } else {
        0.0
    }
}

fn close_frames(a: CGRect, b: CGRect) -> bool {
    [
        (a.origin.x, b.origin.x),
        (a.origin.y, b.origin.y),
        (a.size.width, b.size.width),
        (a.size.height, b.size.height),
    ]
    .into_iter()
    .all(|(a, b)| (a - b).abs() <= 3.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_ids_and_committed_web_hosts() {
        for id in [
            "com.google.Chrome",
            "com.brave.Browser",
            "org.mozilla.firefox",
            "com.apple.Safari",
        ] {
            assert!(Browser::identify(id).is_some(), "{id}");
        }
        assert!(Browser::identify("com.apple.TextEdit").is_none());
        assert_eq!(
            page_host("https://WWW.Example.com./path?q=test", false).as_deref(),
            Some("www.example.com")
        );
        assert_eq!(
            page_host("example.com/path", true).as_deref(),
            Some("example.com")
        );
        assert!(page_host("chrome://omnibox.top-chrome/", false).is_none());
        assert!(page_host("file:///tmp/example.com", true).is_none());
        assert!(page_host("example.com other", true).is_none());
    }
}
