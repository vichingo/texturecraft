use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The file an OpenXR runtime installs to say where its library is
#[derive(Deserialize)]
struct ManifestFile {
    runtime: RuntimeEntry,
}

#[derive(Deserialize)]
struct RuntimeEntry {
    library_path: PathBuf,
    #[serde(default, rename = "VALVE_runtime_is_steamvr")]
    is_steamvr: bool,
}

/// An installed OpenXR runtime
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RuntimeManifest {
    pub library: PathBuf,
    pub is_steamvr: bool,
}

impl RuntimeManifest {
    /// Read the manifest's `text`, stored at `path`. A relative library path starts at the manifest.
    pub fn parse(path: &Path, text: &str) -> Result<RuntimeManifest, String> {
        let file: ManifestFile = serde_json::from_str(text).map_err(|error| format!("{}: {error}", path.display()))?;
        let folder = path.parent().unwrap_or(Path::new(""));

        Ok(RuntimeManifest { library: folder.join(file.runtime.library_path), is_steamvr: file.runtime.is_steamvr })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_is_found_from_the_manifests_folder() {
        let relative = RuntimeManifest::parse(Path::new("vr/runtime.json"), r#"{"runtime": {"library_path": "bin/client.dll"}}"#).unwrap();
        assert_eq!(relative.library, Path::new("vr/bin/client.dll"));
        assert!(!relative.is_steamvr);

        let absolute = std::env::temp_dir().join("client.dll");
        let text = serde_json::json!({"runtime": {"library_path": &absolute, "VALVE_runtime_is_steamvr": true}}).to_string();
        let manifest = RuntimeManifest::parse(Path::new("vr/runtime.json"), &text).unwrap();
        assert_eq!(manifest.library, absolute);
        assert!(manifest.is_steamvr);
    }

    #[test]
    fn a_damaged_manifest_is_an_error() {
        for text in ["", "{}", r#"{"runtime": {}}"#, r#"{"runtime": {"library_path": 3}}"#] {
            assert!(RuntimeManifest::parse(Path::new("runtime.json"), text).is_err(), "{text}");
        }
    }
}
