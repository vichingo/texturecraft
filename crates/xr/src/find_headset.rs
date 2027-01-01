use std::path::PathBuf;

use openxr::{ApplicationInfo, ExtensionSet, FormFactor, Version};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use crate::runtime_entry::open_runtime;
use crate::runtime_manifest::RuntimeManifest;
use crate::{Headset, HeadsetStatus};

/// Selects another runtime than the registered one, as the OpenXR loader defines it
const RUNTIME_VARIABLE: &str = "XR_RUNTIME_JSON";

const RUNTIME_KEY: &str = r"SOFTWARE\Khronos\OpenXR\1";
const STEAMVR_PROCESS: &str = "vrserver.exe";

/// Look for a connected headset. SteamVR starts when it is asked for a headset, so it is only
/// asked while it is already running. May take a moment: call it off the UI thread.
pub fn find_headset() -> HeadsetStatus {
    let Some(path) = active_manifest() else { return HeadsetStatus::NoRuntime };

    // An uninstalled runtime can leave its registration behind
    let Ok(text) = std::fs::read_to_string(&path) else { return HeadsetStatus::NoRuntime };

    let manifest = match RuntimeManifest::parse(&path, &text) {
        Ok(manifest) => manifest,
        Err(error) => return HeadsetStatus::Failed(error),
    };
    if manifest.is_steamvr && !steamvr_runs() {
        return HeadsetStatus::RuntimeNotRunning;
    }

    ask_runtime(&manifest).unwrap_or_else(HeadsetStatus::Failed)
}

fn active_manifest() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(RUNTIME_VARIABLE).filter(|path| !path.is_empty()) {
        return Some(path.into());
    }

    let key = windows_registry::LOCAL_MACHINE.open(RUNTIME_KEY).ok()?;
    key.get_string("ActiveRuntime").ok().filter(|path| !path.is_empty()).map(PathBuf::from)
}

fn steamvr_runs() -> bool {
    let Ok(mut system) = System::new() else { return false };
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    system.processes().values().any(|process| process.name().eq_ignore_ascii_case(STEAMVR_PROCESS))
}

/// Ask through a connection that closes again, so the runtime does not count TextureCraft as a running VR app
fn ask_runtime(manifest: &RuntimeManifest) -> Result<HeadsetStatus, String> {
    let entry = open_runtime(&manifest.library)?;
    let application = ApplicationInfo {
        application_name: "TextureCraft",
        application_version: 1,
        engine_name: "TextureCraft",
        engine_version: 1,
        api_version: Version::new(1, 0, 0),
    };
    let instance = entry.create_instance(&application, &ExtensionSet::default(), &[], &()).map_err(|error| error.to_string())?;

    let system = match instance.system(FormFactor::HEAD_MOUNTED_DISPLAY) {
        Ok(system) => system,
        Err(openxr::sys::Result::ERROR_FORM_FACTOR_UNAVAILABLE) => return Ok(HeadsetStatus::NoHeadset),
        Err(error) => return Err(error.to_string()),
    };
    let name = instance.system_properties(system).map_err(|error| error.to_string())?.system_name;
    let runtime = instance.properties().map_err(|error| error.to_string())?.runtime_name;

    Ok(HeadsetStatus::Ready(Headset { name, runtime }))
}
