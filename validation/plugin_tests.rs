//! Phase-1 plugin loader tests: manifests, the `[plugins]` table, and the
//! registry seam. The checked-in fixture is `validation/fixtures/demo-plugin`;
//! scratch projects are built in a temp dir per test.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use xrml::config::Config;
use xrml::plugins::{self, TagKind};
use xrml::project::Project;

const FIXTURE_MANIFEST: &str = include_str!("fixtures/demo-plugin/plugin.toml");

fn scratch(test_name: &str) -> PathBuf {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("xrml_plugin_tests_{}_{}", test_name, now));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Write a plugin.toml whose `name` is `name` into `dir`.
fn write_plugin(dir: &Path, name: &str, schema: u32, xrml: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        format!(
            "manifest_schema = {}\nname = \"{}\"\nversion = \"0.1.0\"\nxrml = \"{}\"\n\n[[tags]]\nname = \"greet\"\nkind = \"void\"\n",
            schema, name, xrml
        ),
    )
    .unwrap();
}

/// The checked-in fixture loads, and its `greet` tag is a known void tag.
#[test]
fn fixture_plugin_loads_and_declares_greet() {
    let manifest = plugins::parse_manifest(FIXTURE_MANIFEST).unwrap();
    assert_eq!(manifest.name, "demo");
    assert_eq!(manifest.manifest_schema, plugins::MANIFEST_SCHEMA);
    assert_eq!(manifest.tags.len(), 1);
    assert_eq!(manifest.tags[0].name, "greet");
    assert_eq!(manifest.tags[0].kind, TagKind::Void);
}

/// A fixture project whose single plugin is valid: after registration the
/// plugin's tag is known to the engine — a page using it renders instead of
/// failing with "Unknown HRML directive".
#[test]
fn valid_plugin_tag_is_known_to_the_engine() {
    let root = scratch("valid");
    let plugin_dir = root.join("demo-plugin");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(plugin_dir.join("plugin.toml"), FIXTURE_MANIFEST).unwrap();

    let config = Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\n").unwrap();
    assert_eq!(config.plugins.len(), 1);

    let mut project = Project::new(config).with_base_path(&root);
    project.register_plugin_tags(&root).unwrap();
    project.add_file("pages/index.hrml".to_string(), "<greet/>".to_string());
    project.parse_all().unwrap();

    // The honest assertion is behavioural: before registration `<greet/>`
    // fails with "Unknown HRML directive 'greet'"; after registration it
    // renders as a self-closing element (phase 1 wires the seam; handlers
    // arrive in a later phase).
    let html = project
        .render("pages/index.hrml", &serde_json::json!({}))
        .expect("plugin-declared tag must render");
    assert_eq!(html, "<greet />");
}

/// An unknown top-level table in xrml.toml is a loud failure, not a silent
/// drop (deny_unknown_fields on the config structs).
#[test]
fn unknown_config_table_is_a_loud_failure() {
    let err = match Config::from_toml("[pluginz]\ndemo = \"somewhere\"\n") {
        Err(e) => e.to_string(),
        Ok(_) => panic!("unknown table [pluginz] must be refused"),
    };
    assert!(
        err.contains("pluginz"),
        "expected the unknown table named in the error, got: {}",
        err
    );
}

/// A manifest with a schema version we do not understand is refused, with
/// the reason in the error.
#[test]
fn wrong_manifest_schema_is_refused_with_reason() {
    let root = scratch("schema");
    let plugin_dir = root.join("demo-plugin");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        "manifest_schema = 2\nname = \"demo\"\nversion = \"0.1.0\"\nxrml = \">=0.1.0\"\n",
    )
    .unwrap();

    let err = plugins::load_plugin("demo", &plugin_dir).unwrap_err();
    assert!(
        err.contains("unsupported manifest_schema 2"),
        "expected the schema reason, got: {}",
        err
    );
}

/// A manifest whose `xrml` range excludes this binary is refused, with the
/// reason in the error.
#[test]
fn bad_xrml_range_is_refused_with_reason() {
    let root = scratch("range");
    let plugin_dir = root.join("demo-plugin");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        "manifest_schema = 1\nname = \"demo\"\nversion = \"0.1.0\"\nxrml = \">=999.0.0\"\n",
    )
    .unwrap();

    let err = plugins::load_plugin("demo", &plugin_dir).unwrap_err();
    assert!(
        err.contains("plugin requires xrml >=999.0.0"),
        "expected the range reason, got: {}",
        err
    );
}

/// A manifest whose `name` disagrees with the key it is listed under is
/// refused.
#[test]
fn name_mismatch_is_refused() {
    let root = scratch("mismatch");
    let plugin_dir = root.join("demo-plugin");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        "manifest_schema = 1\nname = \"not-demo\"\nversion = \"0.1.0\"\nxrml = \">=0.1.0\"\n",
    )
    .unwrap();

    let err = plugins::load_plugin("demo", &plugin_dir).unwrap_err();
    assert!(
        err.contains("does not match the key"),
        "expected the mismatch reason, got: {}",
        err
    );
}

/// A plugin listed in `[plugins]` whose directory has no manifest is a loud
/// failure too — a listed plugin that cannot load must not vanish.
#[test]
fn missing_manifest_is_refused() {
    let root = scratch("missing");
    let err = plugins::load_plugin("demo", &root.join("nowhere")).unwrap_err();
    assert!(err.contains("cannot read"), "{}", err);
}
