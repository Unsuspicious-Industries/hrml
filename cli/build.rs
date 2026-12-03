use crate::ast_log;
use crate::palette::{scan_static_dir, Palette};
use crate::project::load_project_with_plugins;
use std::fs;
use std::path::{Path, PathBuf};
use xrml::paths;

pub fn build_site(
    project_path: &Path,
    log_ast: bool,
    palette: Option<&Palette>,
    query_fixtures: bool,
    plugin_dirs: &[PathBuf],
) -> Result<(), String> {
    let mut project = load_project_with_plugins(project_path, palette, plugin_dirs)?;
    if !project.config.queries.is_empty() && !query_fixtures {
        return Err("Static builds with [queries.*] require explicit --query-fixtures".to_string());
    }
    if query_fixtures {
        project = project.with_query_fixtures_only();
    }

    if log_ast {
        ast_log::write_ast_log(project_path, &project.config)?;
    }

    let dist_path = project_path.join("dist");

    if dist_path.exists() {
        fs::remove_dir_all(&dist_path).map_err(|e| format!("Failed to remove dist: {}", e))?;
    }
    fs::create_dir_all(&dist_path).map_err(|e| format!("Failed to create dist: {}", e))?;

    println!("Building static site to 'dist/'...");

    project.parse_all().map_err(|e| e.to_string())?;

    // Fail loud on a `<?use?>` that names no defined component - a typo or a
    // component missing from the shared library - rather than shipping silent
    // empty output.
    let undefined = project.undefined_component_uses();
    if !undefined.is_empty() {
        let mut msg = String::from("Undefined component(s) referenced:\n");
        for (page, id) in &undefined {
            msg.push_str(&format!(
                "  {page}: <?use id=\"{id}\"?> - no such component\n"
            ));
        }
        return Err(msg);
    }

    // Fail loud on a colour written as a literal rather than as a token, for
    // a project that asked for that guarantee. The palette resolution already
    // rejects a LEFTOVER token; this rejects the bypass, which it cannot see
    // because `background: white` is valid CSS.
    //
    // The scope-safety findings (selector hygiene, viewport @media) are
    // part of the same lint but start as WARNINGS: the contract stages
    // enforcement ("Scope-safety lint, warn-only, then clean usi-ui
    // components"), and the existing component libraries still carry
    // viewport @media and id selectors that only their owners may clean.
    if project.config.strict_colors {
        let literals = &project.style_findings;
        if !literals.is_empty() {
            let mut errors = String::new();
            for (file, finding) in literals {
                let line = format!(
                    "  {}:{}: {}: {} - use a design token, e.g. var(--accent)\n",
                    file, finding.line, finding.property, finding.literal
                );
                match finding.severity {
                    xrml::lint::Severity::Error => errors.push_str(&line),
                    xrml::lint::Severity::Warning => {
                        eprintln!("[WARN] scope-safety: {}:{}: {} ({})", file, finding.line, finding.literal, finding.property);
                    }
                }
            }
            if !errors.is_empty() {
                let mut msg =
                    String::from("Colour literal(s) in <?style?> (strict_colors is on):\n");
                msg.push_str(&errors);
                return Err(msg);
            }
        }
    }

    // Each page expands to one or more concrete routes: a static page is a single
    // route, while a dynamic `[param]` page fans out over the collection it binds
    // (see `xrml::paths`). Render every concrete route and write it under dist/.
    let page_paths: Vec<String> = project.pages().map(String::from).collect();
    let mut rendered_count = 0;
    for path in page_paths {
        if !path.starts_with("pages/") {
            continue;
        }

        let params = paths::route_params(&path);
        let page_nodes = project
            .get_file(&path)
            .and_then(|f| f.tree.as_ref())
            .map(|t| t.nodes.clone())
            .unwrap_or_default();
        let bindings = paths::expand(&params, &page_nodes, project_path);

        for binding in bindings {
            let data = serde_json::to_value(&binding).unwrap_or_else(|_| serde_json::json!({}));
            let html = project
                .render(&path, &data)
                .map_err(|e| format!("Failed to render {}: {}", path, e))?;

            let out_name = paths::output_path(&path, &binding);
            let out_path = dist_path.join(&out_name);
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create {}: {}", parent.display(), e))?;
            }
            // A finished page carries no meaningful surrounding whitespace; emit it
            // tidily (trimmed, single trailing newline) so output is stable however
            // the page was authored - explicit loads or auto-layout.
            let document = format!("{}\n", html.trim());
            fs::write(&out_path, &document)
                .map_err(|e| format!("Failed to write {}: {}", out_name, e))?;
            rendered_count += 1;
        }
    }

    // Static assets are copied verbatim except text files that reference
    // palette tokens, which are resolved like templates. A leftover token in
    // either is a hard error - shipping a site with an unresolvable design
    // token is the same class of bug as an undefined component.
    let static_src = project_path.join(&project.config.static_path);
    let static_dst = dist_path.join(&project.config.static_path);
    let entries = scan_static_dir(&static_src, palette)?;
    for (rel, bytes) in entries {
        let out_path = static_dst.join(&rel);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {}", parent.display(), e))?;
        }
        fs::write(&out_path, &bytes).map_err(|e| format!("Failed to write {}: {}", rel, e))?;
    }

    // A plugin's static assets are copied into the same static/ tree, with
    // palette resolution like any other text asset, and the site's own files
    // (written above) winning on a name clash. Content-hashed mounts are the
    // eventual design; until then identical paths are what keep the built
    // tree byte-identical to the assembled-tree builds.
    let plugin_statics: Vec<(String, std::path::PathBuf)> = project
        .plugins
        .iter()
        .filter_map(|p| p.static_dir().map(|d| (p.manifest.name.clone(), d)))
        .collect();
    for (name, dir) in plugin_statics {
        let entries = scan_static_dir(&dir, palette)?;
        for (rel, bytes) in entries {
            let out_path = static_dst.join(&rel);
            if out_path.exists() {
                continue; // the site's own asset wins
            }
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create {}: {}", parent.display(), e))?;
            }
            fs::write(&out_path, &bytes)
                .map_err(|e| format!("Failed to write plugin {} asset {}: {}", name, rel, e))?;
        }
    }

    println!("Done! {} pages rendered to dist/", rendered_count);
    println!(
        "Run '{} serve' to preview the built site.",
        env!("CARGO_BIN_NAME")
    );

    Ok(())
}
