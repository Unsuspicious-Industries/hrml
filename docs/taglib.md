# XRML Tag Library

This document describes the built-in tag library, metadata tags, and extension model.

## Core Composition Tags

- `<?load file="..."?>` include another template
- `<?slot id="..."?> ... </?slot?>` declare replaceable slot
- `<?block slot="..."?> ... </?block?>` fill a slot
- `<?component id="..."?> ... </?component?>` declare reusable component
- `<?use id="..."?> ... </?use?>` instantiate component and pass blocks
- `<?compose op="sum|product"?> ... <?then?> ... </?compose?>` algebraic composition
- `<?bind var="x" from="path"?> ... </?bind?>` scoped binding
- `<?scope mode="m"?> ... <?/scope?>` mode boundary: renders a `<div>` with
  `data-usi-scope`, `data-usi-mode` and `container-type:inline-size`; the
  mode's tokens are emitted per reachable mode (`:where([data-usi-mode=…])`),
  and `mode.role` in CSS resolves cross-mode (`color: hacky.accent` →
  `var(--hacky-accent)`). Innermost scope wins by inheritance

## Data and Control Tags

- `<?set id="k" value="v"?>` set scalar variable
- `<?get id="k"?>` get variable or JSON path
- `<?if cond="expr"?> ... <?else?> ... </?if?>` conditional render
- `<?for in="item in data.items"?> ... </?for?>` array iteration

## Content Feature Tags

- `<?mdx file="content/post.mdx"?>` markdown/MDX render with math delimiter pass
- `<?markdown file="content/post.md"?>` markdown render with math delimiter pass
- `<?markdownfm file="content/post.md" as="post"?>` render markdown and expose frontmatter JSON in variable `post`
- `<?latex formula="x^2+y^2" mode="inline|block"?>` latex wrapper tag

## Metadata and Head Tags

- `<?title value="My Title"?>`
- `<?meta name="description" content="..."?>`
- `<?linktag rel="canonical" href="https://..."?>`
- `<?og name="title" content="..."?>` -> `property="og:title"`
- `<?twitter name="card" content="summary_large_image"?>` -> `name="twitter:card"`
- `<?charset value="UTF-8"?>`
- `<?viewport content="width=device-width,initial-scale=1"?>`
- `<?canonical href="https://..."?>`
- `<?description content="..."?>`
- `<?robots content="index,follow"?>`
- `<?stylesheet href="/assets/site.css"?>`
- `<?script src="/assets/app.js" defer?>`

### Variable Resolution in Meta Tags

For meta-like tags, values prefixed with `$` are resolved from template context.

Example:

```xrml
<?set id="page_title" value="USI"?>
<?title value="$page_title"?>
<?og name="title" content="$page_title"?>
```

## Extension System

`Engine` supports custom tag registration through `TagRegistry`.

### Register a custom void tag

A handler is `Arc<dyn Fn(&TagCtx, &BTreeMap<String, String>) -> Result<TagOutput, String> + Send + Sync>`:
it can close over state, it receives render-time state in `TagCtx` (the
enclosing `<?scope?>`'s mode), and its output is **escaped** — there is no
raw-string path from a handler to the page. `TagOutput::Text` is escaped when
rendered; `TagOutput::Nodes` is typed `ONode` markup whose escaping is a
property of the type.

```rust
use xrml::template::Engine;
use xrml::features::{TagCtx, TagOutput};
use std::collections::BTreeMap;
use std::sync::Arc;

let mut engine = Engine::new("./templates");
engine.register_void_tag("stamp", Arc::new(|_ctx: &TagCtx, attrs: &BTreeMap<String, String>| {
    let value = attrs.get("value").cloned().unwrap_or_default();
    Ok(TagOutput::Text(format!("{}", value)))   // escaped when rendered
}));
```

Spelled `<?stamp value="…"/>` in a template. `register_void_tag_fn` /
`register_block_tag_fn` are conveniences for text-producing handlers.

### Register a custom block tag

```rust
use xrml::template::Engine;
use xrml::features::{TagCtx, TagOutput};
use std::sync::Arc;

let mut engine = Engine::new("./templates");
engine.register_block_tag_fn("wrap", |_ctx, attrs, inner| {
    let class = attrs.get("class").cloned().unwrap_or_else(|| "box".into());
    // `inner` is the rendered children as a typed node; embedding it in a
    // typed builder keeps the escaping guarantees. A returned String is
    // escaped text instead.
    Ok(format!("wrapped:{}", class))
});
```

The registry is intended for domain-specific tags and plug-in style
extension. A plugin (see `src/plugins.rs`) declares its operators in
`plugin.toml` (`[[tags]]`); the implementation ships with the pinned binary
(`src/features/builtin_tags.rs`) — a declared tag with no implementation
here is a loud load error. Plugins also contribute templates (components,
layouts, pages, optionally under a `mount` namespace), mode token tables
(`[[modes]]`, bound by `<?scope mode="…"?>`), and function declarations
(`[[functions]]`).

## OXML (Oxidized Markup Language)

For Rust-native composable HTML construction, XRML exposes OXML utilities in `src/features/oxml.rs`.

Key types:

- `ONode`: algebraic node enum (`Text`, `Raw`, `Elem`, `Fragment`, `Empty`)
- `OElemBuilder`: native builder API
- `doc(head, body)`: full document helper

Core algebraic operations:

- `a.then(b)` to concatenate fragments
- `a + b` as an alias for concatenation
- `node.wrap("section")` to wrap a node in a parent tag
- `node.map_text(f)` for structural text transforms
- `node.render_pretty()` for debug-friendly output

Example:

```rust
use xrml::features::{doc, ONode};

let head = ONode::elem("title").text("USI").build();

let body = ONode::elem("main")
    .class("page")
    .child(ONode::elem("h1").text("Hello").build())
    .child(ONode::elem("p").text("Composable Rust HTML").build())
    .build();

let html = doc(head, body);
```
