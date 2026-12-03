use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const MANIFEST_SCHEMA: u32 = 1;

/// A tag a plugin declares, and the kind of node it renders as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagKind {
    Void,
    Block,
}

/// One `[[tags]]` entry in a plugin manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagDecl {
    pub name: String,
    pub kind: TagKind,
}

/// One plugin's manifest, loaded from a `plugin.toml`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    pub manifest_schema: u32,
    pub name: String,
    /// SemVer of the plugin itself.
    pub version: String,
    /// Range of `xrml` versions this plugin supports, e.g. `">=0.1, <0.2"`.
    /// The host refuses to load a plugin whose range excludes it.
    pub xrml: String,
    /// Declared tags; `[[tags]]` entries with `name` and `kind`.
    #[serde(default)]
    pub tags: Vec<TagDecl>,
    /// Where this manifest was loaded from; not part of the file.
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

/// Parse a plugin manifest, validating the schema version and the `xrml`
/// range against the running binary.
pub fn parse_manifest(raw: &str) -> Result<PluginManifest, String> {
    let manifest: PluginManifest = toml::from_str(raw)
        .map_err(|e| format!("invalid plugin manifest: {}", e))?;
    if manifest.manifest_schema != MANIFEST_SCHEMA {
        return Err(format!(
            "unsupported manifest_schema {} (expected {})",
            manifest.manifest_schema, MANIFEST_SCHEMA
        ));
    }
    let host = parse_version(env!("CARGO_PKG_VERSION"))
        .map_err(|e| format!("host version unparsable: {}", e))?;
    if !version_in_range(&host, &manifest.xrml)? {
        return Err(format!(
            "plugin requires xrml {} but this is xrml {}",
            manifest.xrml,
            env!("CARGO_PKG_VERSION")
        ));
    }
    Ok(manifest)
}

/// Parse `major.minor.patch` (pre-release/build suffixes ignored).
pub fn parse_version(s: &str) -> Result<(u64, u64, u64), String> {
    let core = s.split(['-', '+']).next().unwrap_or(s);
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return Err(format!("expected major.minor.patch, got {:?}", s));
    }
    let mut out = [0u64; 3];
    for (i, p) in parts.iter().enumerate() {
        out[i] = p
            .parse()
            .map_err(|_| format!("expected numeric component in {:?}", s))?;
    }
    Ok((out[0], out[1], out[2]))
}

/// True if `version` satisfies every comparator in `range`.
/// Comparators are separated by commas or whitespace: `>=`, `<=`, `>`, `<`,
/// `=`, or a bare version (exact match).
pub fn version_in_range(version: &(u64, u64, u64), range: &str) -> Result<bool, String> {
    for cmp in range.split([',', ' ']).filter(|s| !s.is_empty()) {
        let (op, ver) = match cmp.find(|c| ">=<".contains(c)) {
            Some(0) => {
                let split = if cmp.starts_with(">=") || cmp.starts_with("<=") {
                    2
                } else {
                    1
                };
                (&cmp[..split], &cmp[split..])
            }
            Some(_) => return Err(format!("bad comparator {:?} in range {:?}", cmp, range)),
            None => ("=", cmp),
        };
        let bound = parse_version(ver)?;
        let ok = match op {
            ">=" => version >= &bound,
            "<=" => version <= &bound,
            ">" => version > &bound,
            "<" => version < &bound,
            "=" => version == &bound,
            _ => unreachable!(),
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Load one plugin manifest from `dir/plugin.toml`.
///
/// `expected_name` is the key this plugin is listed under (in `[plugins]` or on
/// the command line); the manifest must agree with it.
pub fn load_plugin(expected_name: &str, dir: &Path) -> Result<PluginManifest, String> {
    let manifest_path = dir.join("plugin.toml");
    let raw = std::fs::read_to_string(&manifest_path).map_err(|e| {
        format!(
            "plugin {:?}: cannot read {}: {}",
            expected_name,
            manifest_path.display(),
            e
        )
    })?;
    let mut manifest = parse_manifest(&raw)?;
    if manifest.name != expected_name {
        return Err(format!(
            "plugin {:?}: manifest `name = {:?}` does not match the key it is loaded under",
            expected_name, manifest.name
        ));
    }
    manifest.path = Some(dir.to_path_buf());
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_parses_and_validates_schema() {
        let ok = parse_manifest(
            "manifest_schema = 1\nname = \"demo\"\nversion = \"0.1.0\"\nxrml = \">=0.1.0\"",
        )
        .unwrap();
        assert_eq!(ok.name, "demo");
        let err = parse_manifest(
            "manifest_schema = 2\nname = \"demo\"\nversion = \"0.1.0\"\nxrml = \">=0.1.0\"",
        )
        .unwrap_err();
        assert!(err.contains("unsupported manifest_schema 2"), "{}", err);
    }

    #[test]
    fn xrml_range_refuses_out_of_range_host() {
        let host = parse_version(env!("CARGO_PKG_VERSION")).unwrap();
        assert!(version_in_range(&host, ">=0.1.0").unwrap());
        assert!(!version_in_range(&host, ">=999.0.0").unwrap());
        let err = version_in_range(&host, "junk").unwrap_err();
        assert!(err.contains("expected"), "{}", err);
    }
}
