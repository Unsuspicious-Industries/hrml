//! Operator implementations compiled into this `xrml` binary.
//!
//! Plugins are manifests: they declare node kinds, they cannot carry code.
//! A declared tag therefore needs an implementation that ships with the
//! pinned binary — this module is that library, keyed by tag name. A plugin
//! declaring a tag that is not here fails to load, loudly: the plugin cannot
//! arrive from outside the pinned system, so an unknown operator is a
//! manifest typo or a binary too old for the plugin, and either way the
//! build must stop rather than render an empty node.
//!
//! The demo handlers below are the fixture used by `validation/plugin_tests.rs`
//! and the shape every real operator follows:
//!
//! * they receive [`TagCtx`] (render-time state: the enclosing scope's mode),
//! * they build typed [`ONode`] markup, so attributes and text escape by
//!   construction — there is no string-and-hope path.

use crate::oxml::{ElemTag, ONode};
use super::tags::{TagCtx, TagOutput, VoidTagHandler, BlockTagHandler};
use std::collections::BTreeMap;
use std::sync::Arc;

/// `demo-badge` — a void operator: `<span class="usi-badge" data-mode=…>label</span>`.
/// The enclosing mode reaches the output through `TagCtx`, which is the
/// stateful part: the same page renders different badges in different scopes.
fn demo_badge(ctx: &TagCtx, attrs: &BTreeMap<String, String>) -> Result<TagOutput, String> {
    let label = attrs.get("label").cloned().unwrap_or_default();
    let builder = crate::oxml::ContentBuilder::new(ElemTag::content("span"))
        .class("usi-badge")
        .data("mode", ctx.mode.clone().unwrap_or_default());
    if let Some(tone) = attrs.get("tone") {
        return Ok(TagOutput::Nodes(
            builder.data("tone", tone).text(label).build(),
        ));
    }
    Ok(TagOutput::Nodes(builder.text(label).build()))
}

/// `demo-note` — a block operator: wraps the rendered children in a
/// `<div class="usi-note …">`. The children arrive as a typed node and are
/// embedded, not re-parsed; the `kind` attribute is escaped by the builder.
fn demo_note(
    _ctx: &TagCtx,
    attrs: &BTreeMap<String, String>,
    inner: &ONode,
) -> Result<TagOutput, String> {
    let kind = attrs.get("kind").cloned().unwrap_or_else(|| "info".into());
    Ok(TagOutput::Nodes(
        crate::oxml::ContentBuilder::new(ElemTag::content("div"))
            .class(format!("usi-note usi-note-{}", kind))
            .child(inner.clone())
            .build(),
    ))
}

/// The built-in void operator for `name`, if this binary implements one.
pub fn builtin_void(name: &str) -> Option<VoidTagHandler> {
    match name {
        "demo-badge" => Some(Arc::new(demo_badge)),
        _ => None,
    }
}

/// The built-in block operator for `name`, if this binary implements one.
pub fn builtin_block(name: &str) -> Option<BlockTagHandler> {
    match name {
        "demo-note" => Some(Arc::new(demo_note)),
        _ => None,
    }
}
