//! The custom tag registry - plugin node kinds, reachable from the binary.
//!
//! History: handlers used to be bare `fn` pointers whose `String` output was
//! wrapped `ONode::raw` - no state, and unescaped HTML straight into the page.
//! Both faults are fixed by the type of the handler itself:
//!
//! * **State** - a handler is `Arc<dyn Fn …>`, so a registration can close
//!   over whatever the plugin needs (configuration, counters, connections),
//!   and every call receives a [`TagCtx`] carrying the render-time state the
//!   engine holds (the enclosing mode, set by a `<?scope?>`).
//!
//! * **Escaping** - a handler returns a [`TagOutput`], not a `String`. There
//!   is no raw-string path: [`TagOutput::Text`] is escaped when rendered, and
//!   [`TagOutput::Nodes`] is a typed [`ONode`] tree whose text and attribute
//!   escaping is a property of the type. A handler that wants HTML builds
//!   elements; it cannot hand back a string and hope.

use crate::oxml::ONode;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Render-time state handed to every handler call.
#[derive(Debug, Clone, Default)]
pub struct TagCtx {
    /// The nearest enclosing `<?scope?>`'s mode, or `None` outside any scope.
    /// Mirrors the `mode` context variable the scope node sets.
    pub mode: Option<String>,
}

/// What a handler produces. No variant carries unescaped HTML as a bare
/// string: `Text` is escaped on render, `Nodes` escapes through `ONode`.
#[derive(Debug, Clone)]
pub enum TagOutput {
    /// Plain text - escaped when rendered.
    Text(String),
    /// Typed markup. `ONode::Raw` inside is the audited escape hatch and is
    /// listed by `xrml check`; everything else escapes.
    Nodes(ONode),
}

pub type VoidTagHandler =
    Arc<dyn Fn(&TagCtx, &BTreeMap<String, String>) -> Result<TagOutput, String> + Send + Sync>;
pub type BlockTagHandler = Arc<
    dyn Fn(&TagCtx, &BTreeMap<String, String>, &ONode) -> Result<TagOutput, String> + Send + Sync,
>;

#[derive(Clone, Default)]
pub struct TagRegistry {
    void_handlers: std::collections::HashMap<String, VoidTagHandler>,
    block_handlers: std::collections::HashMap<String, BlockTagHandler>,
}

impl TagRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_void(&mut self, name: &str, handler: VoidTagHandler) {
        self.void_handlers.insert(name.to_string(), handler);
    }

    pub fn register_block(&mut self, name: &str, handler: BlockTagHandler) {
        self.block_handlers.insert(name.to_string(), handler);
    }

    pub fn has_void(&self, name: &str) -> bool {
        self.void_handlers.contains_key(name)
    }

    pub fn has_block(&self, name: &str) -> bool {
        self.block_handlers.contains_key(name)
    }

    /// True when `name` is registered at all (void or block) - used by the
    /// component-`<?use?>` prop capture, which must not swallow plugin tags.
    pub fn has(&self, name: &str) -> bool {
        self.has_void(name) || self.has_block(name)
    }

    pub fn render_void(
        &self,
        name: &str,
        ctx: &TagCtx,
        attrs: &BTreeMap<String, String>,
    ) -> Option<Result<TagOutput, String>> {
        self.void_handlers.get(name).map(|h| h(ctx, attrs))
    }

    pub fn render_block(
        &self,
        name: &str,
        ctx: &TagCtx,
        attrs: &BTreeMap<String, String>,
        inner: &ONode,
    ) -> Option<Result<TagOutput, String>> {
        self.block_handlers.get(name).map(|h| h(ctx, attrs, inner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn void_handlers_carry_state() {
        let mut registry = TagRegistry::new();
        // A handler closing over state: the label prefix is captured, not global.
        let prefix = "state:".to_string();
        registry.register_void(
            "stateful",
            Arc::new(move |_ctx, attrs| {
                let label = attrs.get("label").cloned().unwrap_or_default();
                Ok(TagOutput::Text(format!("{}{}", prefix, label)))
            }),
        );
        let out = registry
            .render_void("stateful", &TagCtx::default(), &BTreeMap::new())
            .unwrap()
            .unwrap();
        match out {
            TagOutput::Text(s) => assert_eq!(s, "state:"),
            other => panic!("expected Text, got {:?}", other),
        }
    }
}
