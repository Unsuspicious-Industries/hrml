//! Phase-2 plugin loader tests: manifests, the `[plugins]` table, template
//! contribution under a mount, the operator registry (state + escaping),
//! mode loading, and function declarations.
//!
//! Checked-in fixtures:
//! * `fixtures/demo-plugin` — the manifest plus component/mode content.
//! * `fixtures/scope-project` — a page with two nested scopes over those
//!   modes.
//!
//! Scratch projects are built in a temp dir per test.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use xrml::config::Config;
use xrml::plugins::{self, TagKind};
use xrml::project::Project;

const FIXTURE_MANIFEST: &str = include_str!("fixtures/demo-plugin/plugin.toml");
const FIXTURE_PAGE: &str = include_str!("fixtures/scope-project/templates/pages/index.xrml");
const FIXTURE_COMPONENT: &str = include_str!("fixtures/demo-plugin/components/note-card.xrml");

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

/// The checked-in fixture manifest parses, validates, and declares the
/// phase-2 contributions: two operators, mounted templates, two modes, and
/// one function.
#[test]
fn fixture_manifest_declares_phase2_contributions() {
    let manifest = plugins::parse_manifest(FIXTURE_MANIFEST).unwrap();
    assert_eq!(manifest.name, "demo");
    assert_eq!(manifest.manifest_schema, plugins::MANIFEST_SCHEMA);
    assert_eq!(manifest.tags.len(), 2);
    assert_eq!(manifest.tags[0].name, "demo-badge");
    assert_eq!(manifest.tags[0].kind, TagKind::Void);
    assert_eq!(manifest.tags[1].name, "demo-note");
    assert_eq!(manifest.tags[1].kind, TagKind::Block);
    assert_eq!(manifest.template_dir("components"), Some("components"));
    assert_eq!(manifest.mount(), "");
    assert_eq!(manifest.modes.len(), 2);
    assert_eq!(manifest.functions.len(), 1);
    manifest.validate_functions().unwrap();
}

/// deny_unknown_fields on the manifest: a misspelled table is a loud error.
#[test]
fn unknown_manifest_table_is_a_loud_failure() {
    let err = plugins::parse_manifest(
        "manifest_schema = 1\nname = \"demo\"\nversion = \"0.1.0\"\nxrml = \">=0.1.0\"\n\n[[tagz]]\nname = \"x\"\nkind = \"void\"\n",
    )
    .unwrap_err();
    assert!(err.contains("tagz"), "{}", err);
}

/// A declared operator the binary has no implementation for fails the load
/// loudly - plugins are manifests; their code ships with the pinned binary.
#[test]
fn declared_tag_without_builtin_implementation_is_refused() {
    let root = scratch("no-builtin");
    let plugin_dir = root.join("demo-plugin");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        "manifest_schema = 1\nname = \"demo\"\nversion = \"0.1.0\"\nxrml = \">=0.1.0\"\n\n[[tags]]\nname = \"nosuchop\"\nkind = \"void\"\n",
    )
    .unwrap();

    let config = Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\n").unwrap();
    let mut project = Project::new(config).with_base_path(&root);
    let err = project.register_plugin_tags(&root).unwrap_err();
    assert!(
        err.contains("no implementation"),
        "expected the no-implementation reason, got: {}",
        err
    );
}

/// A fixture page using the demo operators renders through the builtin
/// handlers: typed output (escaped text and attributes), and the enclosing
/// scope's mode reaches the handler as state.
#[test]
fn builtin_operator_renders_with_state_and_escaping() {
    let root = scratch("builtin");
    let plugin_dir = root.join("demo-plugin");
    fs::create_dir_all(plugin_dir.join("modes")).unwrap();
    fs::write(plugin_dir.join("plugin.toml"), FIXTURE_MANIFEST).unwrap();
    for (mode, ground, accent, scheme) in [("corporate", "#ffffff", "#3730a3", "light"), ("functional", "#141414", "#00c8ff", "dark")] {
        fs::write(
            plugin_dir.join(format!("modes/{}.toml", mode)),
            format!("ground = \"{}\"\nsurface = \"#222\"\nink = \"#333\"\nink_dim = \"#555\"\nrule = \"#ddd\"\naccent = \"{}\"\nok = \"#15803d\"\nwarn = \"#a16207\"\nbad = \"#b91c1c\"\ncolor_scheme = \"{}\"\n", ground, accent, scheme),
        )
        .unwrap();
    }

    let config = Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\n").unwrap();
    let mut project = Project::new(config).with_base_path(&root);
    project.register_plugin_tags(&root).unwrap();

    // Outside any scope: no mode; the label is text, not markup.
    project.add_file("pages/index.xrml".to_string(), "<?demo-badge label=\"a<b\"/>".to_string());
    project.parse_all().unwrap();
    let html = project.render("pages/index.xrml", &serde_json::json!({})).unwrap();
    assert!(
        html.contains("<span class=\"usi-badge\" data-mode=\"\">a&lt;b</span>"),
        "handler output must be escaped and typed: {}",
        html
    );
}

/// Two plugins claiming the same tag name is a loud error, not a silent
/// last-writer-wins.
#[test]
fn duplicate_tag_across_plugins_is_refused() {
    let root = scratch("dup");
    for name in ["demo-plugin", "other-plugin"] {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("plugin.toml"),
            format!(
                "manifest_schema = 1\nname = \"{}\"\nversion = \"0.1.0\"\nxrml = \">=0.1.0\"\n\n[[tags]]\nname = \"demo-badge\"\nkind = \"void\"\n",
                name.trim_end_matches("-plugin")
            ),
        )
        .unwrap();
    }
    let config = Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\nother = \"other-plugin\"\n").unwrap();
    let mut project = Project::new(config).with_base_path(&root);
    let err = project.register_plugin_tags(&root).unwrap_err();
    assert!(
        err.contains("already registered"),
        "expected the duplicate reason, got: {}",
        err
    );
}

/// A function with an unknown effect is refused; duplicate function names
/// within a plugin are refused.
#[test]
fn function_declarations_are_validated() {
    let root = scratch("functions");
    let dir = root.join("demo-plugin");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        "manifest_schema = 1\nname = \"demo\"\nversion = \"0.1.0\"\nxrml = \">=0.1.0\"\n\n[[functions]]\nname = \"demo.ping\"\neffect = \"explode\"\n",
    )
    .unwrap();
    let config = Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\n").unwrap();
    let mut project = Project::new(config).with_base_path(&root);
    let err = project.register_plugin_tags(&root).unwrap_err();
    assert!(
        err.contains("expected \"read\" or \"write\""),
        "expected the effect reason, got: {}",
        err
    );

    // Duplicate within one plugin.
    fs::write(
        dir.join("plugin.toml"),
        "manifest_schema = 1\nname = \"demo\"\nversion = \"0.1.0\"\nxrml = \">=0.1.0\"\n\n[[functions]]\nname = \"demo.ping\"\neffect = \"read\"\n\n[[functions]]\nname = \"demo.ping\"\neffect = \"write\"\n",
    )
    .unwrap();
    let mut project = Project::new(Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\n").unwrap())
        .with_base_path(&root);
    let err = project.register_plugin_tags(&root).unwrap_err();
    assert!(
        err.contains("declared twice"),
        "expected the duplicate reason, got: {}",
        err
    );
}

/// A mode file missing a core role is refused with the role named.
#[test]
fn mode_missing_core_role_is_refused() {
    let root = scratch("mode-core");
    let dir = root.join("demo-plugin");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        "manifest_schema = 1\nname = \"demo\"\nversion = \"0.1.0\"\nxrml = \">=0.1.0\"\n\n[[modes]]\nname = \"corporate\"\nfile = \"modes/corporate.toml\"\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("modes")).unwrap();
    fs::write(dir.join("modes/corporate.toml"), "ground = \"#fff\"\naccent = \"#3730a3\"\n").unwrap();

    let config = Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\n").unwrap();
    let mut project = Project::new(config).with_base_path(&root);
    let err = project.register_plugin_tags(&root).unwrap_err();
    assert!(
        err.contains("core role"),
        "expected the core-role reason, got: {}",
        err
    );
}

/// The checked-in fixture plugin loads end to end through the loader path:
/// its component lands in the file map at the unmounted key, is found by the
/// component search, and its operators + modes render.
#[test]
fn fixture_plugin_templates_modes_and_page_render() {
    let root = scratch("fixture");
    let demo_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("validation/fixtures/demo-plugin");

    // Assemble the fixture project: xrml.toml points at the demo plugin by
    // relative path, resolved against the project root.
    let project_dir = root.join("scope-project");
    fs::create_dir_all(project_dir.join("templates/pages")).unwrap();
    fs::write(project_dir.join("xrml.toml"), "[plugins]\ndemo = \"../demo-plugin\"\n").unwrap();
    let demo_target = root.join("demo-plugin");
    copy_dir(&demo_src, &demo_target);
    let config = Config::from_toml("[plugins]\ndemo = \"../demo-plugin\"\n").unwrap();
    let mut project = Project::new(config).with_base_path(&project_dir);
    project.add_file("pages/index.xrml".to_string(), FIXTURE_PAGE.to_string());
    project.register_plugin_tags(&project_dir).unwrap();
    project.load_plugin_templates(None).unwrap();
    project.parse_all().unwrap();

    // The plugin's component is in the map under the unmounted key.
    assert!(project.get_file("components/note-card.xrml").is_some());

    let html = project
        .render("pages/index.xrml", &serde_json::json!({}))
        .expect("fixture page with two nested scopes must render");

    // Two nested scope roots. Attributes render in BTreeMap order, so the
    // mode precedes the scope id on the same div.
    let outer = html
        .find("<div data-usi-mode=\"corporate\" data-usi-scope=\"s0\"")
        .expect("outer scope root");
    let inner = html
        .find("<div data-usi-mode=\"functional\" data-usi-scope=\"s1\"")
        .expect("inner scope root");
    assert!(outer < inner, "scopes must nest: {}", html);
    // The container is a div with container-type inline-size.
    assert!(html.contains("style=\"container-type:inline-size\""), "{}", html);

    // Per-mode token blocks: the bare role tokens per scope element, and the
    // namespaced cross-mode tokens at :root.
    assert!(
        html.contains(":where([data-usi-mode=\"corporate\"])"),
        "{}",
        html
    );
    assert!(
        html.contains(":where([data-usi-mode=\"functional\"])"),
        "{}",
        html
    );
    assert!(html.contains("--corporate-accent: #3730a3;"), "{}", html);
    assert!(html.contains("--functional-accent: #00c8ff;"), "{}", html);
}

/// The demo operators see the nearest scope's mode as handler state: the
/// same operator inside different scopes renders different data-mode.
#[test]
fn scope_mode_reaches_operator_state() {
    let root = scratch("operator-state");
    let demo_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("validation/fixtures/demo-plugin");
    let demo_target = root.join("demo-plugin");
    copy_dir(&demo_src, &demo_target);

    let config = Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\n").unwrap();
    let mut project = Project::new(config).with_base_path(&root);
    project.register_plugin_tags(&root).unwrap();
    project.add_file(
        "pages/index.xrml".to_string(),
        "<?scope mode=\"corporate\"?><?demo-badge label=\"x\"/><?/scope?>".to_string(),
    );
    project.parse_all().unwrap();
    let html = project.render("pages/index.xrml", &serde_json::json!({})).unwrap();
    assert!(html.contains("data-mode=\"corporate\""), "{}", html);
}

/// A plugin's component is usable from a page with no explicit load: the
/// component search crosses the project boundary into the plugin directory.
#[test]
fn plugin_component_is_in_the_search_path() {
    let root = scratch("search");
    let demo_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("validation/fixtures/demo-plugin");
    let demo_target = root.join("demo-plugin");
    copy_dir(&demo_src, &demo_target);

    let config = Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\n").unwrap();
    let mut project = Project::new(config).with_base_path(&root);
    project.register_plugin_tags(&root).unwrap();
    project.load_plugin_templates(None).unwrap();
    project.add_file(
        "pages/index.xrml".to_string(),
        FIXTURE_COMPONENT_REPAGE.to_string(),
    );
    project.parse_all().unwrap();

    let undefined = project.undefined_component_uses();
    assert!(
        undefined.is_empty(),
        "plugin components must resolve: {:?}",
        undefined
    );
    let html = project.render("pages/index.xrml", &serde_json::json!({})).unwrap();
    assert!(html.contains("note-card"), "{}", html);
    // The component's own operator renders inside the component.
    assert!(html.contains("usi-note-info"), "{}", html);
    // And the component's token-only CSS ships with it.
    assert!(html.contains(".note-card {"), "{}", html);
}

/// A site component with the same id as a plugin component wins: the site's
/// file is loaded first and stays.
#[test]
fn site_component_overrides_plugin_component() {
    let root = scratch("override");
    let demo_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("validation/fixtures/demo-plugin");
    copy_dir(&demo_src, &root.join("demo-plugin"));

    let config = Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\n").unwrap();
    let mut project = Project::new(config).with_base_path(&root);
    project.register_plugin_tags(&root).unwrap();
    // Site's own fork of note-card, loaded first.
    project.add_file(
        "components/note-card.xrml".to_string(),
        "<?component id=\"note-card\"?><div class=\"site-fork\">site</div><?/component?>".to_string(),
    );
    project.load_plugin_templates(None).unwrap();
    project.add_file(
        "pages/index.xrml".to_string(),
        "<?use id=\"note-card\"?></?use?>".to_string(),
    );
    project.parse_all().unwrap();
    let html = project.render("pages/index.xrml", &serde_json::json!({})).unwrap();
    assert!(html.contains("site-fork"), "{}", html);
    assert!(!html.contains("note-card-label"), "{}", html);
}

/// `<?scope?>` with a mode no plugin provides is a loud render error naming
/// the known modes.
#[test]
fn unknown_scope_mode_is_a_loud_error() {
    let root = scratch("unknown-mode");
    let config = Config::from_toml("").unwrap();
    let mut project = Project::new(config).with_base_path(&root);
    project.add_file(
        "pages/index.xrml".to_string(),
        "<?scope mode=\"futurist\"?><p>x</p><?/scope?>".to_string(),
    );
    project.parse_all().unwrap();
    let err = project
        .render("pages/index.xrml", &serde_json::json!({}))
        .unwrap_err();
    assert!(
        err.to_string().contains("not loaded"),
        "expected the unknown-mode reason, got: {}",
        err
    );
}

/// `mode.role` references in CSS resolve to the namespaced tokens.
#[test]
fn mode_qualified_token_references_rewrite() {
    let root = scratch("mode-refs");
    let demo_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("validation/fixtures/demo-plugin");
    copy_dir(&demo_src, &root.join("demo-plugin"));

    let config = Config::from_toml("[plugins]\ndemo = \"demo-plugin\"\n").unwrap();
    let mut project = Project::new(config).with_base_path(&root);
    project.register_plugin_tags(&root).unwrap();
    project.add_file(
        "pages/index.xrml".to_string(),
        concat!(
            "<?styles?>",
            "<?style?>\n.callout { color: functional.accent; }\n<?/style?>",
            "<?scope mode=\"corporate\"?><p class=\"callout\">x</p><?/scope?>",
        ).to_string(),
    );
    project.parse_all().unwrap();
    let html = project.render("pages/index.xrml", &serde_json::json!({})).unwrap();
    assert!(
        html.contains("color: var(--functional-accent);"),
        "mode.role must rewrite to var(--mode-role): {}",
        html
    );
    assert!(!html.contains("functional.accent"), "{}", html);
}

const FIXTURE_COMPONENT_REPAGE: &str = "<?styles?><?use id=\"note-card\"?></?use?>";

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}
