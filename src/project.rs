use crate::config::Config;
use crate::plugins::{PluginManifest, TagKind};
use crate::template::resolve::{self, extract_load_targets};
use crate::template::{
    Engine, Node, TemplateAst, TemplateError, TemplateErrorPhase, TemplateResult,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone)]
pub struct HrFile {
    pub path: String,
    pub text: String,
    pub tree: Option<TemplateAst>,
}

impl HrFile {
    pub fn new(path: String, text: String) -> Self {
        Self {
            path,
            text,
            tree: None,
        }
    }

    pub fn parse(&mut self) -> TemplateResult<()> {
        if self.tree.is_none() {
            let ast = Engine::parse_source_with_path(&self.text, Some(&self.path))?;
            self.tree = Some(ast);
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct Project {
    pub config: Config,
    pub files: BTreeMap<String, HrFile>,
    pub dependency_order: Vec<String>,
    /// Colour literals found in `<?style?>` blocks, recorded as each file is
    /// read and *before* any palette substitution.
    ///
    /// The order matters. A palette turns `USI_INK_DIM` into `#5a5a5a`, so a
    /// lint that ran afterwards would report a hex the author never wrote and
    /// accuse a correctly tokenised stylesheet of hardcoding a colour. Only
    /// the pre-substitution source can distinguish "asked for a role" from
    /// "picked a colour".
    pub style_findings: Vec<(String, crate::lint::Finding)>,
    engine: Engine,
    /// Loaded plugins, in `[plugins]` order: manifest + resolved directory.
    /// The CLI reads this to load the plugins' template files and static
    /// assets into the project/build; the project itself only needs the
    /// component prefixes for `is_component_file`.
    pub plugins: Vec<LoadedPlugin>,
    /// Tag names already registered, so two plugins claiming one name is a
    /// loud error instead of a silent last-writer-wins.
    registered_tags: std::collections::BTreeSet<String>,
}

/// A plugin that loaded successfully.
#[derive(Clone, Debug)]
pub struct LoadedPlugin {
    pub manifest: PluginManifest,
    /// Absolute directory the manifest was loaded from.
    pub dir: PathBuf,
    /// Project-relative path prefixes under which the plugin's component
    /// files live in `files` (e.g. `"components"` for an unmounted plugin,
    /// `"usi/components"` for `mount = "usi"`).
    pub component_prefixes: Vec<String>,
}

impl LoadedPlugin {
    /// The project-relative key a plugin template file loads under.
    pub fn key_for(&self, category: &str, rel_path: &str) -> String {
        self.manifest.template_key(category, rel_path)
    }

    /// Absolute path of the plugin's static directory, if declared.
    pub fn static_dir(&self) -> Option<std::path::PathBuf> {
        self.manifest
            .static_assets
            .as_ref()
            .map(|s| self.dir.join(&s.dir))
    }

    /// Absolute path of one of the plugin's template directories.
    pub fn template_dir(&self, category: &str) -> Option<std::path::PathBuf> {
        self.manifest
            .template_dir(category)
            .map(|d| self.dir.join(d))
    }

    /// The plugin's declared functions: `(name, effect)`.
    pub fn functions(&self) -> Vec<(String, String)> {
        self.manifest
            .functions
            .iter()
            .map(|f| (f.name.clone(), f.effect.clone()))
            .collect()
    }
}

impl Project {
    pub fn new(config: Config) -> Self {
        Self {
            config: config.clone(),
            files: BTreeMap::new(),
            engine: Engine::with_config(&config),
            dependency_order: Vec::new(),
            style_findings: Vec::new(),
            plugins: Vec::new(),
            registered_tags: std::collections::BTreeSet::new(),
        }
    }

    /// Record the findings in `source`'s `<?style?>` blocks, which must be
    /// the file's text as written, before any palette substitution. See
    /// `style_findings`.
    pub fn lint_styles(&mut self, path: &str, source: &str) {
        for (offset, css) in crate::lint::style_blocks(source) {
            let mut findings = crate::lint::color_literals(&css);
            findings.extend(crate::lint::selector_issues(&css));
            findings.extend(crate::lint::viewport_media(&css));
            for mut finding in findings {
                // `style_blocks` gives the line the block body starts on; the
                // finding's line is relative to that body.
                finding.line += offset;
                self.style_findings.push((path.to_string(), finding));
            }
        }
    }

    pub fn with_base_path(mut self, path: &std::path::Path) -> Self {
        let mut engine = Engine::new(path.to_string_lossy().as_ref());
        engine = engine.with_site_name(self.config.site_name.clone());
        if let Some(ref desc) = self.config.site_description {
            engine = engine.with_description(Some(desc.clone()));
        }
        engine = engine.with_favicon(self.config.favicon.clone());
        engine = engine.with_site_url(self.config.site_url.clone());
        engine = engine.with_globals(self.config.globals.clone());
        self.engine = engine.with_query_catalog(self.config.queries.clone(), path);
        self
    }

    /// Load every plugin listed in `config.plugins` (paths resolved against
    /// `project_root`) and wire what it declares into the project:
    ///
    /// * **operators** — each declared tag is matched against the binary's
    ///   built-in implementations (`features::builtin_tags`). A declared tag
    ///   with no implementation here is a loud error: plugins are manifests,
    ///   their code ships with the pinned binary, so an unknown operator is
    ///   a typo or a version mismatch, never something to render as empty.
    ///   Two plugins claiming one tag name is an error too.
    /// * **modes** — each `[[modes]]` token table is loaded and registered
    ///   with the engine, so `<?scope mode="…"?>` can bind it.
    /// * **functions** — declared and validated (unique names, known
    ///   effect); serving them is a later phase.
    /// * **templates** — only *recorded* here (component prefixes); the CLI
    ///   loads the actual files, because palette substitution is a CLI
    ///   concern. See `LoadedPlugin`.
    ///
    /// Failure is loud: a manifest with a schema we do not understand, an
    /// `xrml` range excluding this binary, or a `name` not matching its key
    /// stops the build.
    pub fn register_plugin_tags(&mut self, project_root: &std::path::Path) -> Result<(), String> {
        let plugins: Vec<(String, std::path::PathBuf)> = self
            .config
            .plugins
            .iter()
            .map(|(name, path)| {
                let dir = if path.is_absolute() {
                    path.clone()
                } else {
                    project_root.join(path)
                };
                (name.clone(), dir)
            })
            .collect();
        for (name, dir) in &plugins {
            let manifest = crate::plugins::load_plugin(name, dir)?;
            self.add_plugin(manifest, dir.clone())?;
        }
        Ok(())
    }

    /// Wire one loaded plugin into this project. `dir` must be absolute.
    pub fn add_plugin(&mut self, manifest: PluginManifest, dir: PathBuf) -> Result<(), String> {
        manifest.validate_functions()?;

        for tag in &manifest.tags {
            if !self.registered_tags.insert(tag.name.clone()) {
                return Err(format!(
                    "plugin {:?}: tag {:?} is already registered by another plugin",
                    manifest.name, tag.name
                ));
            }
            match tag.kind {
                TagKind::Void => {
                    let handler = crate::features::builtin_tags::builtin_void(&tag.name)
                        .ok_or_else(|| {
                            format!(
                                "plugin {:?}: declares tag {:?} but this xrml binary has no \
                                 implementation for it; the plugin needs a newer binary",
                                manifest.name, tag.name
                            )
                        })?;
                    self.engine.register_void_tag(&tag.name, handler);
                }
                TagKind::Block => {
                    let handler = crate::features::builtin_tags::builtin_block(&tag.name)
                        .ok_or_else(|| {
                            format!(
                                "plugin {:?}: declares tag {:?} but this xrml binary has no \
                                 implementation for it; the plugin needs a newer binary",
                                manifest.name, tag.name
                            )
                        })?;
                    self.engine.register_block_tag(&tag.name, handler);
                }
            }
        }

        for decl in &manifest.modes {
            let tokens = crate::plugins::load_mode_tokens(&dir, decl)?;
            self.engine.add_mode(&decl.name, tokens);
        }

        let component_prefixes = manifest
            .templates
            .as_ref()
            .filter(|t| t.components.is_some())
            .map(|t| {
                let mount = manifest.mount();
                let dir_name = t.components.as_deref().unwrap_or("components");
                let dir_name = dir_name.trim_matches('/');
                if mount.is_empty() {
                    dir_name.to_string()
                } else {
                    format!("{}/{}", mount, dir_name)
                }
            })
            .into_iter()
            .collect();

        // A standalone Engine (endpoints, dev server) renders through its own
        // disk-based component library; give it the plugin's directory too,
        // ahead of the site's own so a site component still wins.
        if let Some(comp_dir) = manifest.template_dir("components") {
            let abs = dir.join(comp_dir);
            self.engine
                .push_component_path_front(abs.to_string_lossy().to_string());
        }

        self.plugins.push(LoadedPlugin {
            manifest,
            dir,
            component_prefixes,
        });
        Ok(())
    }

    /// The plugin whose manifest declares `mode`, if any — for diagnostics.
    pub fn plugin_providing_mode(&self, mode: &str) -> Option<&str> {
        self.plugins
            .iter()
            .find(|p| p.manifest.modes.iter().any(|m| m.name == mode))
            .map(|p| p.manifest.name.as_str())
    }

    /// Load every template file a loaded plugin contributes (components,
    /// layouts, pages) into the file map, under the key the manifest's
    /// `mount` spells: `mount = ""` puts them on exactly the paths an
    /// assembled tree would have had, which is what keeps existing sites
    /// byte-identical. The site's own files were loaded first; on a key
    /// collision the site's file stays and the plugin's is skipped — the
    /// last-writer-wins override rule, with the fork visible as a file in
    /// the site tree.
    ///
    /// `apply` is the palette substitution (a CLI concern), applied AFTER the
    /// lint records what was written: see `style_findings`.
    pub fn load_plugin_templates(
        &mut self,
        apply: Option<&dyn Fn(&str) -> Result<String, String>>,
    ) -> Result<(), String> {
        let plugins = self.plugins.clone();
        for plugin in &plugins {
            for category in ["components", "layouts", "pages"] {
                let Some(dir) = plugin.template_dir(category) else {
                    continue;
                };
                let base = dir.clone();
                for file in template_files_under(&dir) {
                    let rel = file
                        .strip_prefix(&base)
                        .map_err(|e| e.to_string())?
                        .to_string_lossy()
                        .to_string();
                    let key = plugin.key_for(category, &format!("{}/{}", category, rel));
                    if self.get_file(&key).is_some() {
                        continue; // the site's own file wins
                    }
                    let mut content = std::fs::read_to_string(&file).map_err(|e| {
                        format!(
                            "plugin {:?}: cannot read {}: {}",
                            plugin.manifest.name,
                            file.display(),
                            e
                        )
                    })?;
                    self.lint_styles(&key, &content);
                    if let Some(apply) = apply {
                        content = apply(&content)?;
                    }
                    self.add_file(key, content);
                }
            }
        }
        Ok(())
    }

    /// `[templates] components = ["/abs/dir", …]`: component search may
    /// leave the project directory. Absolute entries are loaded from disk,
    /// keyed by their absolute path (which is also what `is_component_file`
    /// prefix-matches against), site files first as everywhere else.
    pub fn load_out_of_tree_components(
        &mut self,
        apply: Option<&dyn Fn(&str) -> Result<String, String>>,
    ) -> Result<(), String> {
        let absolute: Vec<String> = self
            .config
            .component_paths
            .iter()
            .filter(|p| std::path::Path::new(p.as_str()).is_absolute())
            .cloned()
            .collect();
        for dir in absolute {
            let base = std::path::PathBuf::from(&dir);
            for file in template_files_under(&base) {
                let key = file.to_string_lossy().to_string();
                if self.get_file(&key).is_some() {
                    continue;
                }
                let mut content = std::fs::read_to_string(&file)
                    .map_err(|e| format!("Failed to read {}: {}", file.display(), e))?;
                self.lint_styles(&key, &content);
                if let Some(apply) = apply {
                    content = apply(&content)?;
                }
                self.add_file(key, content);
            }
        }
        Ok(())
    }

    pub fn with_query_fixtures_only(mut self) -> Self {
        self.engine = self.engine.with_query_fixtures_only();
        self
    }

    pub fn add_file(&mut self, path: String, text: String) {
        self.files.insert(path.clone(), HrFile::new(path, text));
    }

    pub fn get_file(&self, path: &str) -> Option<&HrFile> {
        self.files.get(path)
    }

    pub fn get_file_mut(&mut self, path: &str) -> Option<&mut HrFile> {
        self.files.get_mut(path)
    }

    pub fn update_file(&mut self, path: &str, text: String) -> TemplateResult<()> {
        let file = self.files.get_mut(path).ok_or_else(|| {
            TemplateError::code(
                TemplateErrorPhase::Resolve,
                format!("File not found: {}", path),
            )
            .with_template_path(path)
        })?;
        file.text = text;
        file.tree = None;
        file.parse()
    }

    pub fn parse_all(&mut self) -> TemplateResult<()> {
        for file in self.files.values_mut() {
            file.parse()?;
        }
        Ok(())
    }

    /// Compute topological resolution order (sinks first).
    pub fn resolve_order(&self) -> TemplateResult<Vec<String>> {
        let mut deps_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut loaded_by: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for (path, file) in &self.files {
            let tree = match file.tree.as_ref() {
                Some(t) => t,
                None => continue,
            };
            let loads = extract_load_targets(&tree.nodes);
            let owned: Vec<String> = loads
                .into_iter()
                .filter(|t| self.files.contains_key(t))
                .collect();
            if !owned.is_empty() {
                for t in &owned {
                    loaded_by.entry(t.clone()).or_default().push(path.clone());
                }
                deps_of.insert(path.clone(), owned);
            }
        }

        let mut in_degree: BTreeMap<String, usize> =
            self.files.keys().map(|k| (k.clone(), 0)).collect();
        for (path, deps) in &deps_of {
            in_degree.insert(path.clone(), deps.len());
        }

        let mut queue: Vec<String> = in_degree
            .iter()
            .filter(|(_, &deg)| deg == 0)
            .map(|(k, _)| k.clone())
            .collect();
        let mut order = Vec::new();

        while let Some(node) = queue.pop() {
            order.push(node.clone());
            if let Some(dependents) = loaded_by.get(&node) {
                for dep in dependents {
                    if let Some(deg) = in_degree.get_mut(dep) {
                        *deg -= 1;
                        if *deg == 0 {
                            queue.push(dep.clone());
                        }
                    }
                }
            }
        }

        if order.len() != self.files.len() {
            let remaining: Vec<&str> = self
                .files
                .keys()
                .filter(|k| !order.contains(k))
                .map(|s| s.as_str())
                .collect();
            let mut msg = String::from("Circular dependency. Remaining: ");
            for r in &remaining {
                msg.push_str(r);
                msg.push_str(", ");
            }
            return Err(TemplateError::code(TemplateErrorPhase::Resolve, msg));
        }

        Ok(order)
    }

    /// Fully resolve a file's `<?load?>`s against the in-memory file map (no I/O).
    fn resolve(&self, path: &str) -> TemplateResult<Vec<Node>> {
        let tree = self
            .files
            .get(path)
            .and_then(|f| f.tree.as_ref())
            .ok_or_else(|| {
                TemplateError::code(
                    TemplateErrorPhase::Resolve,
                    format!("File not parsed: {}", path),
                )
                .with_template_path(path)
            })?;

        let fetch = |file: &str| -> TemplateResult<Vec<Node>> {
            self.files
                .get(file)
                .and_then(|f| f.tree.as_ref())
                .map(|t| t.nodes.clone())
                .ok_or_else(|| {
                    TemplateError::code(
                        TemplateErrorPhase::Resolve,
                        format!("Loaded file not found: {}", file),
                    )
                    .with_template_path(file)
                })
        };

        let nodes = resolve::with_default_layout(
            &tree.nodes,
            self.config.default_layout.as_deref(),
            &self.config.auto_imports,
        );
        let mut visited = vec![path.to_string()];
        let resolved = resolve::resolve_loads(&nodes, &fetch, &mut visited, true)?;

        // Prepend the shared component library: every `<?component?>` defined
        // under a configured component path is registered for this page, so it
        // can be used with no `<?load?>`. Definitions emit nothing, so order is
        // irrelevant to output. Explicit loads still work (and simply re-define).
        let mut out = self.component_library();
        out.extend(resolved);
        // Scope ids are assigned per render on this freshly-cloned tree, in
        // lexical order, so they are deterministic across builds.
        crate::template::assign_scope_ids(&mut out);
        Ok(out)
    }

    /// True when `path` lives under one of the configured component
    /// directories — the project's own (relative to the template root) or a
    /// plugin's (`component_prefixes`, which may point anywhere in the file
    /// map, including outside the project directory for a mounted plugin).
    fn is_component_file(&self, path: &str) -> bool {
        let in_config = self.config.component_paths.iter().any(|dir| {
            path == dir || path.starts_with(&format!("{}/", dir.trim_end_matches('/')))
        });
        in_config
            || self.plugins.iter().any(|plugin| {
                plugin.component_prefixes.iter().any(|prefix| {
                    path == prefix || path.starts_with(&format!("{}/", prefix.trim_end_matches('/')))
                })
            })
    }

    /// Collect every `<?component?>` definition from every component-library
    /// file - the implicit prelude prepended to each rendered page.
    fn component_library(&self) -> Vec<Node> {
        let mut defs = Vec::new();
        for (path, file) in &self.files {
            if self.is_component_file(path) {
                if let Some(tree) = file.tree.as_ref() {
                    resolve::collect_components(&tree.nodes, &mut defs);
                }
            }
        }
        defs
    }

    pub fn render(&self, path: &str, data: &Value) -> TemplateResult<String> {
        let nodes = self.resolve(path)?;
        let result = self.engine.render_nodes_from_tree(&nodes, data)?;

        if std::env::var("HRML_DEBUG").is_ok() {
            let html = result.render();
            eprintln!(
                "[DEBUG] render({:?}) → {} nodes → {} bytes",
                path,
                nodes.len(),
                html.len()
            );
            return Ok(html);
        }

        Ok(result.render())
    }

    pub fn render_fragment(&self, path: &str, data: &Value) -> TemplateResult<String> {
        let nodes = self.resolve(path)?;
        let result = self.engine.render_nodes_from_tree(&nodes, data)?;
        Ok(result.render())
    }

    /// Every `<?use id?>` across all pages that names a component no file
    /// defines - reported as `(page, missing_id)`. Resolving each page first
    /// folds in the component library, so this catches typos and components
    /// dropped from a shared library before they ship as silent empty output.
    pub fn undefined_component_uses(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for page in self.pages() {
            if !page.starts_with("pages/") {
                continue;
            }
            if let Ok(nodes) = self.resolve(page) {
                for missing in resolve::unresolved_uses(&nodes) {
                    out.push((page.to_string(), missing));
                }
            }
        }
        out
    }

    pub fn pages(&self) -> impl Iterator<Item = &str> {
        self.files
            .keys()
            .filter(|p| p.ends_with(".hrml"))
            .map(|s| s.as_str())
    }
}

impl Default for Project {
    fn default() -> Self {
        Self::new(Config::default())
    }
}

/// Every `.hrml` file under `dir`, recursively, sorted for determinism.
fn template_files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().map(|e| e == "hrml").unwrap_or(false) {
                out.push(path);
            }
        }
    }
    walk(dir, &mut out);
    out.sort();
    out
}
