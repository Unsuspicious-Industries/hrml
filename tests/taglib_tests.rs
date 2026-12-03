use xrml::template::Engine;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

fn setup(test_name: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = format!("/tmp/hrml_taglib_tests_{}_{}", test_name, now);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(format!("{}/pages", dir)).unwrap();
    dir
}

#[test]
fn test_meta_tag_library_tags_render() {
    let dir = setup("meta");
    fs::write(
        format!("{}/pages/index.hrml", dir),
        r#"<?set id="page_title" value="USI"?>
<?set id="page_desc" value="Deep Research"?>
<?title value="$page_title"?>
<?meta name="description" content="$page_desc"?>
<?og name="title" content="$page_title"?>
<?twitter name="card" content="summary_large_image"?>
<?linktag rel="canonical" href="https://example.com"?>"#,
    )
    .unwrap();

    let engine = Engine::new(&dir);
    let html = engine.render("pages/index.hrml", &json!({})).unwrap();
    assert!(html.contains("<title>USI</title>"), "{}", html);
    assert!(html.contains("name=\"description\""), "{}", html);
    assert!(html.contains("content=\"Deep Research\""), "{}", html);
    assert!(html.contains("property=\"og:title\""), "{}", html);
    assert!(html.contains("name=\"twitter:card\""), "{}", html);
    assert!(html.contains("rel=\"canonical\""), "{}", html);
    assert!(html.contains("href=\"https://example.com\""), "{}", html);
}

// Handlers are `Arc<dyn Fn(&TagCtx, attrs) -> Result<TagOutput, String>>`
// closures: they can carry state, and text output is escaped by the engine
// (the old `fn`-pointer-with-raw-output API is gone).
#[test]
fn test_extendable_tag_registry_custom_tags() {
    use xrml::features::{TagCtx, TagOutput};
    use std::sync::Arc;

    let dir = setup("registry");
    fs::write(
        format!("{}/pages/index.hrml", dir),
        r#"<?stamp value="hello"?>
<?wrap class="fancy"?><p>inside</p></?wrap?>
<?stamp value="<script>"?>"#,
    )
    .unwrap();

    // A handler closing over state: the stamp counter is captured, not global.
    let stamps = std::sync::atomic::AtomicU32::new(0);
    let mut engine = Engine::new(&dir);
    engine.register_void_tag(
        "stamp",
        Arc::new(move |_ctx: &TagCtx, attrs: &BTreeMap<String, String>| {
            stamps.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let value = attrs.get("value").cloned().unwrap_or_default();
            Ok(TagOutput::Text(format!("stamped:{}", value)))
        }),
    );
    engine.register_block_tag(
        "wrap",
        Arc::new(
            |_ctx: &TagCtx, attrs: &BTreeMap<String, String>, inner: &xrml::oxml::ONode| {
                let class = attrs
                    .get("class")
                    .cloned()
                    .unwrap_or_else(|| "box".to_string());
                Ok(TagOutput::Nodes(
                    xrml::oxml::ContentBuilder::new(xrml::oxml::ElemTag::content("div"))
                        .class(class)
                        .child(inner.clone())
                        .build(),
                ))
            },
        ),
    );

    let html = engine.render("pages/index.hrml", &json!({})).unwrap();
    // Text output is escaped, not injected raw: `<script>` must not survive.
    assert!(
        html.contains("stamped:hello"),
        "{}",
        html
    );
    assert!(
        !html.contains("<script>"),
        "handler text output must be escaped: {}",
        html
    );
    assert!(
        html.contains("&lt;script&gt;"),
        "{}",
        html
    );
    assert!(
        html.contains("<div class=\"fancy\"><p>inside</p></div>"),
        "block handler embeds rendered children: {}",
        html
    );
}
