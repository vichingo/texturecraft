use std::path::PathBuf;

use openxr::ExtensionSet;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use crate::connection::{Connection, Inquiry};
use crate::runtime_manifest::RuntimeManifest;
use crate::{Headset, HeadsetStatus};

/// Selects another runtime than the registered one, as the OpenXR loader defines it
const RUNTIME_VARIABLE: &str = "XR_RUNTIME_JSON";

const RUNTIME_KEY: &str = r"SOFTWARE\Khronos\OpenXR\1";
const STEAMVR_PROCESS: &str = "vrserver.exe";

/// Look for a connected headset. SteamVR starts when it is asked for a headset, so it is only
/// asked while it is already running. May take a moment: call it off the UI thread.
pub fn find_headset() -> HeadsetStatus {
    match running_runtime() {
        Ok(manifest) => ask_runtime(&manifest).unwrap_or_else(HeadsetStatus::Failed),
        Err(status) => status,
    }
}

/// The installed runtime when it can be asked for a headset, otherwise why it cannot
pub(crate) fn running_runtime() -> Result<RuntimeManifest, HeadsetStatus> {
    let path = active_manifest().ok_or(HeadsetStatus::NoRuntime)?;

    // An uninstalled runtime can leave its registration behind
    let text = std::fs::read_to_string(&path).map_err(|_| HeadsetStatus::NoRuntime)?;
    let manifest = RuntimeManifest::parse(&path, &text).map_err(HeadsetStatus::Failed)?;
    if manifest.is_steamvr && !steamvr_runs() {
        return Err(HeadsetStatus::RuntimeNotRunning);
    }

    Ok(manifest)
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
    let connection = match Connection::open(manifest, &ExtensionSet::default())? {
        Inquiry::Connected(connection) => connection,
        Inquiry::NoHeadset => return Ok(HeadsetStatus::NoHeadset),
    };
    let name = connection.instance.system_properties(connection.system).map_err(|error| error.to_string())?.system_name;
    let runtime = connection.instance.properties().map_err(|error| error.to_string())?.runtime_name;

    Ok(HeadsetStatus::Ready(Headset { name, runtime }))
}
