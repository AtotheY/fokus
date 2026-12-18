use objc2::{
    rc::{autoreleasepool, Retained},
    runtime::AnyClass,
};
use objc2_foundation::NSString;
use objc2_service_management::{SMAppService, SMAppServiceStatus};

const PLIST: &str = "io.github.rezayov.nomore.recovery.plist";

fn service() -> Result<Retained<SMAppService>, &'static str> {
    if crate::sandbox().is_some() {
        return Err("Background recovery is disabled in a test workspace.");
    }
    AnyClass::get(c"SMAppService").ok_or("Strict mode recovery requires macOS 13 or later.")?;
    let exe = std::env::current_exe().map_err(|_| "Nomore could not locate its app bundle.")?;
    let has_agent = exe
        .parent()
        .and_then(|bin| bin.parent())
        .is_some_and(|contents| contents.join("Library/LaunchAgents").join(PLIST).is_file());
    if !has_agent {
        return Err("Open the packaged Nomore app to enable Strict mode recovery.");
    }
    // SMAppService is available on macOS 13 and later.
    Ok(unsafe { SMAppService::agentServiceWithPlistName(&NSString::from_str(PLIST)) })
}

pub fn status() -> &'static str {
    autoreleasepool(|_| {
        registration_status(service().map(|service| unsafe { service.status() }).ok())
    })
}

fn registration_status(status: Option<SMAppServiceStatus>) -> &'static str {
    match status {
        Some(SMAppServiceStatus::Enabled) => "enabled",
        Some(SMAppServiceStatus::RequiresApproval) => "requiresApproval",
        // macOS can report NotFound for a bundled agent before its first registration.
        Some(SMAppServiceStatus::NotRegistered | SMAppServiceStatus::NotFound) => "disabled",
        _ => "unavailable",
    }
}

pub fn enable() -> Result<(), String> {
    autoreleasepool(|_| {
        let service = service()?;
        register(&service)
    })
}

fn register(service: &SMAppService) -> Result<(), String> {
    let result = unsafe {
        match service.status() {
            SMAppServiceStatus::Enabled => return Ok(()),
            SMAppServiceStatus::RequiresApproval => Ok(()),
            _ => service.registerAndReturnError(),
        }
    };
    match unsafe { service.status() } {
        SMAppServiceStatus::Enabled => Ok(()),
        SMAppServiceStatus::RequiresApproval => {
            Err("Allow Nomore in Login Items, then try again.".into())
        }
        _ => Err(result.err().map_or_else(
            || "Nomore's background recovery could not be enabled.".into(),
            |error| {
                format!(
                    "macOS could not register Nomore’s background recovery. {}",
                    error.localizedDescription()
                )
            },
        )),
    }
}

pub fn disable() {
    autoreleasepool(|_| {
        let Ok(service) = service() else { return };
        unsafe {
            if matches!(
                service.status(),
                SMAppServiceStatus::Enabled | SMAppServiceStatus::RequiresApproval
            ) {
                if let Err(error) = service.unregisterAndReturnError() {
                    eprintln!("Could not unregister Nomore recovery: {error}");
                    crate::logger::log("ERROR", "recovery", &format!("Could not unregister Nomore recovery: {error}"));
                }
            }
        }
    });
}

#[tauri::command]
pub fn open_login_items() {
    if service().is_ok() {
        unsafe { SMAppService::openSystemSettingsLoginItems() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_agent_without_a_registration_can_be_enabled() {
        assert_eq!(
            registration_status(Some(SMAppServiceStatus::NotFound)),
            "disabled"
        );
        assert_eq!(registration_status(None), "unavailable");
    }
}
