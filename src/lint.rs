//! Colour-literal linting - making a palette bypass a build error.
//!
//! A project that resolves design tokens (`--palette`) already fails on a
//! *leftover* `USI_<ROLE>`: a typo, or a role the palette lacks. What it
//! cannot see is a *bypass* - `background: white` is perfectly valid CSS, so
//! the token machinery never gets a chance to object, and the page ships a
//! colour that no palette chose. Swap the palette and the hardcoded value
//! stays put; a card whose background is literally `white` is a white box on a
//! dark palette's page.
//!
//! So the rule "ask for a role, never a hex" needs the same treatment the
//! roles themselves got: it has to be checked, not remembered. This module is
//! that check.
//!
//! ```text
//! lint : CSS → [Finding]
//! ```
//!
//! A finding is a colour written as a literal value rather than as a token.
//! Only *values* are scanned, never property names - otherwise `white-space`
//! reads as the colour `white`, which is the obvious way to get a linter
//! switched off. Values that name a colour indirectly (`var(--ink)`,
//! `currentColor`, `transparent`, `inherit`) are the point of the exercise and
//! are always allowed.

use std::collections::BTreeSet;

/// How a finding acts at build time. Colour literals are `Error`s (a bypass
/// of the token system ships a colour no palette chose). The scope-safety
/// findings start as `Warning`s: the contract stages their enforcement
/// ("Scope-safety lint, warn-only, then clean usi-ui components"), and the
/// component libraries that would fail are not this repository's to edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// One offending declaration or selector: the property (for selectors, the
/// pseudo-property `selector`), the offending text, the 1-based line it sits
/// on, and how the build acts on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub property: String,
    pub literal: String,
    pub severity: Severity,
}

impl Finding {
    pub fn error(line: usize, property: String, literal: String) -> Self {
        Self {
            line,
            property,
            literal,
            severity: Severity::Error,
        }
    }

    pub fn warning(line: usize, property: String, literal: String) -> Self {
        Self {
            line,
            property,
            literal,
            severity: Severity::Warning,
        }
    }
}

/// Colour keywords that carry no palette meaning and are always permitted:
/// they either defer to something else or are the absence of a colour.
const ALLOWED_KEYWORDS: &[&str] = &[
    "transparent",
    "currentcolor",
    "inherit",
    "initial",
    "unset",
    "revert",
    "none",
    "auto",
];

/// The CSS named colours. Deliberately the full set rather than a handful:
/// a linter that catches `white` but not `whitesmoke` teaches people which
/// spelling to use to get around it.
const NAMED_COLORS: &[&str] = &[
    "aliceblue", "antiquewhite", "aqua", "aquamarine", "azure", "beige",
    "bisque", "black", "blanchedalmond", "blue", "blueviolet", "brown",
    "burlywood", "cadetblue", "chartreuse", "chocolate", "coral",
    "cornflowerblue", "cornsilk", "crimson", "cyan", "darkblue", "darkcyan",
    "darkgoldenrod", "darkgray", "darkgreen", "darkgrey", "darkkhaki",
    "darkmagenta", "darkolivegreen", "darkorange", "darkorchid", "darkred",
    "darksalmon", "darkseagreen", "darkslateblue", "darkslategray",
    "darkslategrey", "darkturquoise", "darkviolet", "deeppink", "deepskyblue",
    "dimgray", "dimgrey", "dodgerblue", "firebrick", "floralwhite",
    "forestgreen", "fuchsia", "gainsboro", "ghostwhite", "gold", "goldenrod",
    "gray", "green", "greenyellow", "grey", "honeydew", "hotpink",
    "indianred", "indigo", "ivory", "khaki", "lavender", "lavenderblush",
    "lawngreen", "lemonchiffon", "lightblue", "lightcoral", "lightcyan",
    "lightgoldenrodyellow", "lightgray", "lightgreen", "lightgrey",
    "lightpink", "lightsalmon", "lightseagreen", "lightskyblue",
    "lightslategray", "lightslategrey", "lightsteelblue", "lightyellow",
    "lime", "limegreen", "linen", "magenta", "maroon", "mediumaquamarine",
    "mediumblue", "mediumorchid", "mediumpurple", "mediumseagreen",
    "mediumslateblue", "mediumspringgreen", "mediumturquoise",
    "mediumvioletred", "midnightblue", "mintcream", "mistyrose", "moccasin",
    "navajowhite", "navy", "oldlace", "olive", "olivedrab", "orange",
    "orangered", "orchid", "palegoldenrod", "palegreen", "paleturquoise",
    "palevioletred", "papayawhip", "peachpuff", "peru", "pink", "plum",
    "powderblue", "purple", "rebeccapurple", "red", "rosybrown", "royalblue",
    "saddlebrown", "salmon", "sandybrown", "seagreen", "seashell", "sienna",
    "silver", "skyblue", "slateblue", "slategray", "slategrey", "snow",
    "springgreen", "steelblue", "tan", "teal", "thistle", "tomato",
    "turquoise", "violet", "wheat", "white", "whitesmoke", "yellow",
    "yellowgreen",
];

/// Colour-producing functions that take literal channel values. `color-mix`
/// and `var` are absent on purpose: both take their colour from something
/// else, so they carry a token rather than replacing one.
const COLOR_FUNCTIONS: &[&str] = &["rgb", "rgba", "hsl", "hsla", "hwb", "lab", "lch", "oklab", "oklch"];

/// Every colour literal in `css`, in source order.
///
/// Scans declaration *values* only. The parse is deliberately shallow - CSS
/// that reaches here has already been written by hand into a `<?style?>`
/// block, and a linter that needs a full CSS grammar to say "this is a hex
/// code" is a linter nobody will keep working.
pub fn color_literals(css: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    let stripped = strip_comments(css);

    for (index, raw_line) in stripped.lines().enumerate() {
        let line_no = index + 1;

        // A declaration is `property: value`. Anything without a colon is a
        // selector, a brace or an at-rule, and has no value to inspect.
        // Split off the value at the FIRST colon so that `background:
        // url(a:b)` keeps its whole value.
        let Some((property, rest)) = raw_line.split_once(':') else {
            continue;
        };

        let property = property.trim();
        // Pseudo-selectors (`a:hover {`) are not declarations. They are
        // distinguished by ending in a brace rather than a semicolon.
        if property.is_empty() || rest.trim_end().ends_with('{') {
            continue;
        }

        let value = rest.split(';').next().unwrap_or(rest);

        for literal in literals_in_value(value) {
            findings.push(Finding::error(
                line_no,
                property.to_string(),
                literal,
            ));
        }
    }

    findings
}

/// Scope-safety findings in a stylesheet's selectors. A component cannot
/// know where it will be embedded, so its selectors may not reach past its
/// own markup:
///
/// * a **bare element selector** (`h2 {…}`, `section + section`) restyles
///   every guest subtree, not just the component's own;
/// * an **`#id` selector** binds the component to one instance's id, which a
///   scope re-prefixes;
/// * a **mode name in a selector** (`[data-usi-mode="console"] …`) hard-codes
///   a mode difference that belongs in a token;
/// * `:root`/`html`/`body` are element selectors at their most global.
///
/// All of these are `Warning`s for now (see `Severity`). The parse is
/// deliberately shallow: a *selector line* is a line containing `{`, and the
/// selector is everything before the brace. Attribute values are stripped
/// before the `#` check so `[href="#top"]` is not an id selector.
pub fn selector_issues(css: &str) -> Vec<Finding> {
    let stripped = strip_comments(css);
    let mut findings = Vec::new();
    for (index, raw_line) in stripped.lines().enumerate() {
        let line_no = index + 1;
        let line = raw_line.trim();
        if !line.contains('{') {
            continue; // declarations, continuations, closing braces
        }
        let selector = line.split('{').next().unwrap_or("").trim();
        if selector.is_empty() || selector.starts_with('@') {
            continue; // at-rules handled by viewport_media; nested selectors covered when their own line carries {
        }
        // An id selector anywhere in a compound, except inside [...] where a
        // `#` is just an attribute value.
        let without_attrs = strip_bracket_groups(selector);
        let has_id_selector = without_attrs.contains('#');
        let has_mode_selector = selector.contains("data-usi-mode");
        for part in selector.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            // First simple selector of the first compound: what the rule
            // attaches to before any descendant combinator narrows it.
            let first = part.split([' ', '>', '+', '~']).next().unwrap_or("").trim();
            let bare_element = !first.is_empty()
                && !first.starts_with(['.', '#', '[', ':', '*', '&'])
                && first
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_alphabetic() || c == '_')
                    .unwrap_or(false);
            let global_element = matches!(first, "html" | "body") || part.contains(":root");
            if has_id_selector {
                findings.push(Finding::warning(
                    line_no,
                    "selector".to_string(),
                    format!("#id selector: {}", part),
                ));
                break;
            }
            if has_mode_selector {
                findings.push(Finding::warning(
                    line_no,
                    "selector".to_string(),
                    format!("mode name in selector: {}", part),
                ));
                break;
            }
            if global_element {
                findings.push(Finding::warning(
                    line_no,
                    "selector".to_string(),
                    format!("global element selector: {}", part),
                ));
                break;
            }
            if bare_element {
                findings.push(Finding::warning(
                    line_no,
                    "selector".to_string(),
                    format!("bare element selector: {}", part),
                ));
                break;
            }
        }
    }
    findings
}

/// Viewport-conditional `@media` blocks in a stylesheet. A component sized
/// against the viewport breaks the moment it is embedded in a pane: the
/// contract requires container queries (`@container`) instead. Warned, not
/// errored, while the existing component libraries convert.
pub fn viewport_media(css: &str) -> Vec<Finding> {
    let stripped = strip_comments(css);
    let mut findings = Vec::new();
    for (index, raw_line) in stripped.lines().enumerate() {
        let line = raw_line.trim();
        let is_media = line.starts_with("@media") && line.contains('{');
        let viewport_condition = line.contains("width")
            || line.contains("height")
            || line.contains("aspect-ratio")
            || line.contains("orientation")
            || line.contains("resolution");
        if is_media && viewport_condition {
            findings.push(Finding::warning(
                index + 1,
                "at-rule".to_string(),
                format!("viewport @media: {}", line.trim_end_matches('{').trim()),
            ));
        }
    }
    findings
}

/// Remove `[...]` groups, so a `#` inside an attribute value is not read as
/// an id selector. Unbalanced brackets are returned unchanged - the shallow
/// parse owes no repair to malformed CSS.
fn strip_bracket_groups(selector: &str) -> String {
    let mut out = String::with_capacity(selector.len());
    let mut depth: usize = 0;
    for c in selector.chars() {
        match c {
            '[' => {
                depth += 1;
            }
            ']' => {
                depth = depth.saturating_sub(1);
            }
            _ if depth > 0 => {}
            _ => out.push(c),
        }
    }
    out
}

/// The colour literals inside one declaration value.
fn literals_in_value(value: &str) -> Vec<String> {
    let mut found = BTreeSet::new();

    // Hex: # followed by 3, 4, 6 or 8 hex digits.
    let chars: Vec<char> = value.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if *c != '#' {
            continue;
        }
        let digits: String = chars[i + 1..]
            .iter()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect();
        if matches!(digits.len(), 3 | 4 | 6 | 8) {
            found.insert(format!("#{}", digits));
        }
    }

    // Functional notation and bare keywords. Split on anything that cannot
    // appear in an identifier, so `1px solid white` yields `white`, and
    // `var(--ink)` yields `var` and `--ink` - neither of which is a colour.
    let lowered = value.to_ascii_lowercase();
    for token in lowered
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .filter(|t| !t.is_empty())
    {
        // A custom property reference names a token by definition, and a
        // neutral keyword defers to something else.
        if token.starts_with("--") || ALLOWED_KEYWORDS.contains(&token) {
            continue;
        }
        if COLOR_FUNCTIONS.contains(&token) {
            // Only a call is a colour; `rgb` as a bare word is not.
            if lowered.contains(&format!("{}(", token)) {
                found.insert(format!("{}()", token));
            }
        } else if NAMED_COLORS.contains(&token) {
            found.insert(token.to_string());
        }
    }

    found.into_iter().collect()
}

/// Remove `/* … */`, preserving newlines so line numbers stay true.
fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    let mut in_comment = false;

    while let Some(c) = chars.next() {
        if in_comment {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                in_comment = false;
            } else if c == '\n' {
                out.push('\n');
            }
            continue;
        }
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            in_comment = true;
            continue;
        }
        out.push(c);
    }

    out
}

/// Every `<?style?> … <?/style?>` block in a template, as (offset_line, css).
///
/// Textual rather than AST-based on purpose: the lint wants to report the line
/// an author can go and look at, and a parsed tree has already discarded that.
pub fn style_blocks(source: &str) -> Vec<(usize, String)> {
    const OPEN: &str = "<?style?>";
    const CLOSE: &str = "<?/style?>";

    let mut blocks = Vec::new();
    let mut cursor = 0;

    while let Some(start) = source[cursor..].find(OPEN) {
        let open_at = cursor + start;
        let body_at = open_at + OPEN.len();
        let Some(end) = source[body_at..].find(CLOSE) else {
            break;
        };
        let body = &source[body_at..body_at + end];
        let line_offset = source[..body_at].lines().count();
        blocks.push((line_offset, body.to_string()));
        cursor = body_at + end + CLOSE.len();
    }

    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn literals(css: &str) -> Vec<String> {
        color_literals(css).into_iter().map(|f| f.literal).collect()
    }

    #[test]
    fn flags_hex_and_named_and_functional() {
        assert_eq!(literals("a { color: #fff; }"), vec!["#fff"]);
        assert_eq!(literals("a { background: white; }"), vec!["white"]);
        assert_eq!(literals("a { color: rgba(0,0,0,.1); }"), vec!["rgba()"]);
    }

    #[test]
    fn accepts_tokens_and_neutral_keywords() {
        assert!(literals("a { color: var(--ink); }").is_empty());
        assert!(literals("a { background: transparent; }").is_empty());
        assert!(literals("a { border-color: currentColor; }").is_empty());
        assert!(literals("a { background: color-mix(in srgb, var(--ink) 15%, transparent); }").is_empty());
    }

    #[test]
    fn ignores_property_names_that_contain_a_colour() {
        // The reason values are scanned and declarations are not: `white-space`
        // is a property, not the colour white.
        assert!(literals("a { white-space: nowrap; }").is_empty());
    }

    #[test]
    fn ignores_selectors_and_at_rules() {
        assert!(literals("a:hover { }").is_empty());
        assert!(literals("@media (max-width: 768px) {").is_empty());
    }

    #[test]
    fn ignores_comments() {
        assert!(literals("/* background: white; */\na { color: var(--ink); }").is_empty());
    }

    #[test]
    fn reports_the_line() {
        let found = color_literals("a {\n  color: #123456;\n}");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line, 2);
        assert_eq!(found[0].property, "color");
    }

    #[test]
    fn finds_style_blocks_with_offsets() {
        let src = "<p>x</p>\n<?style?>\n.a { color: red; }\n<?/style?>";
        let blocks = style_blocks(src);
        assert_eq!(blocks.len(), 1);
        assert!(blocks[0].1.contains("color: red"));
    }

    // --- scope safety ---

    fn selector_findings(css: &str) -> Vec<String> {
        selector_issues(css)
            .into_iter()
            .map(|f| f.literal)
            .collect()
    }

    #[test]
    fn flags_bare_element_selectors() {
        assert_eq!(selector_findings("h2 { color: var(--ink); }").len(), 1);
        assert_eq!(selector_findings("section + section { margin: 0; }").len(), 1);
        assert_eq!(selector_findings(".btn-primary:hover { }"), Vec::<String>::new());
        assert_eq!(selector_findings("[aria-selected=\"true\"] { }"), Vec::<String>::new());
        assert_eq!(selector_findings("* { box-sizing: border-box; }"), Vec::<String>::new());
    }

    #[test]
    fn flags_id_selectors_but_not_attribute_values() {
        assert_eq!(selector_findings("#main .row { }"), vec!["#id selector: #main .row"]);
        // A `#` inside an attribute value is not an id selector (and a bare
        // element like `a` is its own finding, not an id one).
        assert!(selector_findings(".link[href=\"#top\"] { }").is_empty());
    }

    #[test]
    fn flags_mode_names_and_global_elements_in_selectors() {
        assert_eq!(
            selector_findings("[data-usi-mode=\"console\"] .card { }").len(),
            1
        );
        assert_eq!(selector_findings(":root { --ink: red; }").len(), 1);
        assert_eq!(selector_findings("html, body { margin: 0; }").len(), 1);
        assert!(selector_findings(".a .b { }").is_empty());
    }

    #[test]
    fn scope_safety_findings_are_warnings() {
        for finding in selector_issues("h2 { } #x { }") {
            assert_eq!(finding.severity, Severity::Warning);
        }
    }

    #[test]
    fn flags_viewport_media_but_not_other_media() {
        let findings = viewport_media("@media (max-width: 768px) { .a { } }");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, Severity::Warning);
        assert!(viewport_media("@media print { .a { } }").is_empty());
        // A declaration mentioning width on a non-@media line is not a hit.
        assert!(viewport_media(".a { max-width: 10rem; }").is_empty());
    }

    #[test]
    fn color_literals_are_errors() {
        let findings = color_literals("a { color: #fff; }");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, Severity::Error);
    }
}
