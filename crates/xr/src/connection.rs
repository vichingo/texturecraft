use openxr::{ApplicationInfo, ExtensionSet, FormFactor, Instance, SystemId, Version};

use crate::native::open_runtime;
use crate::runtime_manifest::RuntimeManifest;

/// An open connection to the runtime and the headset it offers
pub(crate) struct Connection {
    pub(crate) instance: Instance,
    pub(crate) system: SystemId,
}

/// What a runtime that answers has to offer
pub(crate) enum Inquiry {
    Connected(Connection),
    NoHeadset,
}

impl Connection {
    pub(crate) fn open(manifest: &RuntimeManifest, extensions: &ExtensionSet) -> Result<Inquiry, String> {
        let entry = open_runtime(&manifest.library)?;
        let application = ApplicationInfo {
            application_name: "TextureCraft",
            application_version: 1,
            engine_name: "TextureCraft",
            engine_version: 1,
            api_version: Version::new(1, 0, 0),
        };
        let instance = entry.create_instance(&application, extensions, &[], &()).map_err(|error| error.to_string())?;

        match instance.system(FormFactor::HEAD_MOUNTED_DISPLAY) {
            Ok(system) => Ok(Inquiry::Connected(Connection { instance, system })),
            Err(openxr::sys::Result::ERROR_FORM_FACTOR_UNAVAILABLE) => Ok(Inquiry::NoHeadset),
            Err(error) => Err(error.to_string()),
        }
    }
}
