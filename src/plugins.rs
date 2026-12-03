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

/// One `[[tags]]` entry in a plugin manifest: a node kind (an operator) the
/// plugin contributes. The implementation is Rust, compiled into the pinned
/// binary; a declared tag with no implementation in this binary is a loud
/// load error, because a plugin cannot arrive from outside the pinned system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagDecl {
    pub name: String,
    pub kind: TagKind,
}

/// The `[templates]` table: template directories the plugin contributes,
/// loaded into the project under the project's template-root names
/// (`components/…`, `layouts/…`, `pages/…), or under `mount` as a namespace
/// prefix when one is set. `mount = ""` (the default) is what lets an
/// existing tree keep rendering byte-identically: the plugin's files land on
/// exactly the paths the assembled tree used to have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct TemplatesDecl {
    /// Plugin-relative directory of `<?component?>` library files.
    #[serde(default)]
    pub components: Option<String>,
    /// Plugin-relative directory of layouts.
    #[serde(default)]
    pub layouts: Option<String>,
    /// Plugin-relative directory of pages.
    #[serde(default)]
    pub pages: Option<String>,
    /// Namespace prefix under the project's template root. Empty (default)
    /// mounts at the root; `mount = "usi"` puts the plugin's components at
    /// `usi/components/…`.
    #[serde(default)]
    pub mount: Option<String>,
}

/// The `[static]` table: a plugin-relative directory of static assets,
/// copied into the built site's `static/` (site files win on a name clash).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticDecl {
    pub dir: String,
}

/// One `[[modes]]` entry: a named token table (a preset) the plugin ships.
/// The file is a TOML table of role → value; core roles are required.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModeDecl {
    pub name: String,
    pub file: String,
}

/// One `[[functions]]` entry: a typed action the plugin declares. Phase 2
/// declares and validates functions (unique names, known effect) so that a
/// name clash is a build error; serving them is migration step 6.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FunctionDecl {
    pub name: String,
    /// `read` (idempotent, cacheable) or `write` (POST, CSRF, rollback).
    pub effect: String,
}

/// The roles every mode must define (framework contract, `tokens.toml`).
pub const CORE_ROLES: &[&str] = &[
    "ground", "surface", "ink", "ink-dim", "rule", "accent", "ok", "warn", "bad",
];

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
    /// Declared operators: `[[tags]]` entries with `name` and `kind`.
    #[serde(default)]
    pub tags: Vec<TagDecl>,
    /// Declared templates: the `[templates]` table.
    #[serde(default)]
    pub templates: Option<TemplatesDecl>,
    /// Declared static assets: the `[static]` table.
    #[serde(default, rename = "static")]
    pub static_assets: Option<StaticDecl>,
    /// Declared modes: `[[modes]]` entries with `name` and `file`.
    #[serde(default)]
    pub modes: Vec<ModeDecl>,
    /// Declared functions: `[[functions]]` entries with `name` and `effect`.
    #[serde(default)]
    pub functions: Vec<FunctionDecl>,
    /// Where this manifest was loaded from; not part of the file.
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

impl PluginManifest {
    /// The plugin-relative directory that backs a template category, if declared.
    pub fn template_dir(&self, category: &str) -> Option<&str> {
        let templates = self.templates.as_ref()?;
        match category {
            "components" => templates.components.as_deref(),
            "layouts" => templates.layouts.as_deref(),
            "pages" => templates.pages.as_deref(),
            _ => None,
        }
    }

    /// The namespace prefix under the project's template root: `""` mounts
    /// at the root, `Some("usi")` at `usi/`.
    pub fn mount(&self) -> String {
        self.templates
            .as_ref()
            .and_then(|t| t.mount.clone())
            .unwrap_or_default()
            .trim_matches('/')
            .to_string()
    }

    /// The project-relative key a plugin file loads under.
    pub fn template_key(&self, category: &str, rel_path: &str) -> String {
        let mount = self.mount();
        let dir = self
            .template_dir(category)
            .unwrap_or_else(|| category);
        let rel = rel_path
            .strip_prefix(dir)
            .unwrap_or(rel_path)
            .trim_start_matches('/')
            .to_string();
        if mount.is_empty() {
            format!("{}/{}", category, rel)
        } else {
            format!("{}/{}/{}", mount, category, rel)
        }
    }

    /// Validate declared functions: known effect, unique names within the
    /// plugin. Uniqueness across plugins is checked at load time.
    pub fn validate_functions(&self) -> Result<(), String> {
        let mut seen = std::collections::BTreeSet::new();
        for function in &self.functions {
            if function.effect != "read" && function.effect != "write" {
                return Err(format!(
                    "plugin {:?}: function {:?} has effect {:?}; expected \"read\" or \"write\"",
                    self.name, function.name, function.effect
                ));
            }
            if !seen.insert(function.name.clone()) {
                return Err(format!(
                    "plugin {:?}: function {:?} declared twice",
                    self.name, function.name
                ));
            }
        }
        Ok(())
    }
}

/// Load a mode token table from `dir/relative_file`. Values must be scalar;
/// keys are normalised to hyphenated form (`ink_dim` → `ink-dim`), matching
/// how `[globals]` keys become CSS custom properties. Every core role must
/// be present: a mode that cannot answer a core role is not a preset, it is
/// a typo that would surface as an unresolved `var()` in a browser.
pub fn load_mode_tokens(dir: &Path, decl: &ModeDecl) -> Result<BTreeMap<String, String>, String> {
    let path = dir.join(&decl.file);
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "plugin {:?}: mode {:?}: cannot read {}: {}",
            decl.name,
            decl.file,
            path.display(),
            e
        )
    })?;
    let table: toml::Table = toml::from_str(&raw)
        .map_err(|e| format!("plugin {:?}: mode {:?}: {}", decl.name, decl.file, e))?;
    let mut tokens = BTreeMap::new();
    for (key, value) in table {
        let rendered = match &value {
            toml::Value::String(s) => s.clone(),
            toml::Value::Integer(i) => i.to_string(),
            toml::Value::Float(f) => f.to_string(),
            toml::Value::Boolean(b) => b.to_string(),
            other => {
                return Err(format!(
                    "plugin {:?}: mode {:?}: token {:?} must be a scalar, got {}",
                    decl.name,
                    decl.file,
                    key,
                    other.type_str()
                ))
            }
        };
        tokens.insert(key.replace('_', "-"), rendered);
    }
    for role in CORE_ROLES {
        if !tokens.contains_key(*role) {
            return Err(format!(
                "plugin {:?}: mode {:?} is missing the core role {:?}",
                decl.name, decl.file, role
            ));
        }
    }
    Ok(tokens)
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
