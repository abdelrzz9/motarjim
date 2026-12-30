use crate::matching::{rule_matches_element, rule_max_specificity};
use crate::media::{evaluate_media_query, parse_px_value};
use crate::*;
use motarjim_ast::HtmlNode;
use motarjim_ast_css::{MediaCondition, MediaQuery};

/// Accepts parsed stylesheets, matches selectors against DOM elements,
/// resolves the cascade, and computes final styles.
///
/// # Example
///
/// ```rust
/// use motarjim_ast::css::{CssStylesheet, StyleRule, Declaration};
/// use motarjim_ast::Element;
/// use motarjim_css::StyleResolver;
///
/// let mut resolver = StyleResolver::new();
/// resolver.add_stylesheet(CssStylesheet {
///     rules: vec![],
///     source_path: None,
/// });
/// let el = Element::new("div");
/// let values = resolver.resolve(&el);
/// ```
pub struct StyleResolver {
    /// Loaded stylesheets to resolve against.
    stylesheets: Vec<CssStylesheet>,
    /// Viewport dimensions for media query evaluation (width, height).
    viewport: (u32, u32),
    /// Preferred color scheme for `prefers-color-scheme` media feature.
    color_scheme: String,
}

impl StyleResolver {
    /// Create a new empty style resolver with default viewport (1920x1080).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            stylesheets: Vec::new(),
            viewport: (1920, 1080),
            color_scheme: String::new(),
        }
    }

    /// Set the viewport dimensions for media query evaluation.
    pub fn set_viewport(&mut self, width: u32, height: u32) {
        self.viewport = (width, height);
    }

    /// Set the preferred color scheme for media query evaluation.
    pub fn set_color_scheme(&mut self, scheme: String) {
        self.color_scheme = scheme;
    }

    /// Add a parsed stylesheet to the resolver.
    pub fn add_stylesheet(&mut self, sheet: CssStylesheet) {
        self.stylesheets.push(sheet);
    }

    /// Return a reference to the registered stylesheets.
    #[must_use]
    pub fn stylesheets(&self) -> &[CssStylesheet] {
        &self.stylesheets
    }

    /// Resolve the computed style for a single element.
    ///
    /// Uses the registered stylesheets, matching selectors and resolving the
    /// cascade. If a `parent` value is provided, inheritable properties from
    /// the parent are used as the starting point.
    #[must_use]
    pub fn resolve_with_parent(
        &self,
        element: &Element,
        parent: Option<&ComputedValues>,
    ) -> ComputedValues {
        if self.stylesheets.is_empty() && parent.is_none() {
            return ComputedValues::default();
        }
        let mut cascade = Cascade::new();

        for sheet in &self.stylesheets {
            self.collect_matching_declarations(&mut cascade, sheet, element, None);
        }

        let resolved_map = cascade.resolve();
        ComputedValues::from_map(&resolved_map, parent)
    }

    /// Resolve the computed style for a single element with full DOM context.
    ///
    /// This enables combinator-based selector matching (descendant, child,
    /// sibling combinators) by providing access to the node's position in
    /// the DOM tree.
    #[must_use]
    pub fn resolve_with_context(
        &self,
        element: &Element,
        node: &HtmlNode,
        nodes: &[HtmlNode],
        parent: Option<&ComputedValues>,
    ) -> ComputedValues {
        if self.stylesheets.is_empty() && parent.is_none() {
            return ComputedValues::default();
        }
        let mut cascade = Cascade::new();

        for sheet in &self.stylesheets {
            self.collect_matching_declarations(&mut cascade, sheet, element, Some((node, nodes)));
        }

        let resolved_map = cascade.resolve();
        ComputedValues::from_map(&resolved_map, parent)
    }

    /// Resolve the computed style for a single element without a parent context.
    #[must_use]
    pub fn resolve(&self, element: &Element) -> ComputedValues {
        self.resolve_with_parent(element, None)
    }

    /// Resolve computed styles for multiple elements in parallel (uses rayon).
    ///
    /// Each element is resolved independently (no parent-child relationships
    /// are assumed — use [`resolve_with_parent`](Self::resolve_with_parent)
    /// for individual elements when parent style is needed for inheritance).
    #[must_use]
    pub fn resolve_parallel(&self, elements: &[Element]) -> Vec<ComputedValues> {
        use rayon::prelude::*;
        elements
            .par_iter()
            .map(|element| self.resolve(element))
            .collect()
    }

    /// Collect declarations from all rules in a stylesheet that match an element.
    fn collect_matching_declarations(
        &self,
        cascade: &mut Cascade,
        sheet: &CssStylesheet,
        element: &Element,
        dom_context: Option<(&HtmlNode, &[HtmlNode])>,
    ) {
        for rule in &sheet.rules {
            self.collect_from_rule(cascade, rule, element, dom_context);
        }
    }

    /// Collect declarations from a single rule (or nested rules inside at-rules).
    fn collect_from_rule(
        &self,
        cascade: &mut Cascade,
        rule: &CssRule,
        element: &Element,
        dom_context: Option<(&HtmlNode, &[HtmlNode])>,
    ) {
        match rule {
            CssRule::Style(style_rule) => {
                let matches = match dom_context {
                    Some((node, nodes)) => rule_matches_element(style_rule, node, nodes),
                    None => {
                        // Fallback: simple selector matching without DOM context.
                        // This only works for selectors without combinators.
                        style_rule.selectors.iter().any(|sel| {
                            sel.combinators.is_empty()
                                && sel
                                    .simple_selectors
                                    .iter()
                                    .all(|s| s.matches(element))
                        })
                    }
                };
                if matches {
                    let spec = rule_max_specificity(style_rule);
                    cascade.add_declarations(&style_rule.declarations, spec);
                }
            }
            CssRule::Media(media_rule) => {
                // Evaluate the media query against the configured viewport.
                if evaluate_media_query(&media_rule.query, self.viewport, &self.color_scheme) {
                    for nested in &media_rule.rules {
                        self.collect_from_rule(cascade, nested, element, dom_context);
                    }
                }
            }
            CssRule::Supports(supports_rule) => {
                for nested in &supports_rule.rules {
                    self.collect_from_rule(cascade, nested, element, dom_context);
                }
            }
            // Other at-rules (font-face, keyframes, import) do not contribute
            // declarations to the cascade for element styles.
            CssRule::FontFace(_)
            | CssRule::Keyframes(_)
            | CssRule::Import(_)
            | CssRule::Charset(_)
            | CssRule::Namespace(_)
            | CssRule::Page(_)
            | CssRule::Other(_) => {}
        }
    }

    /// Clear all registered stylesheets.
    pub fn clear(&mut self) {
        self.stylesheets.clear();
    }

    /// Collect all unique breakpoint ranges from `@media` rules across all stylesheets.
    ///
    /// Walks the stylesheet tree, extracts `min-width` and `max-width` conditions
    /// from `@media` rules, and returns deduplicated [`BreakpointRange`] values.
    #[must_use]
    pub fn collect_breakpoints(&self) -> Vec<motarjim_ir::BreakpointRange> {
        let mut breakpoints: Vec<motarjim_ir::BreakpointRange> = Vec::new();
        for sheet in &self.stylesheets {
            for rule in &sheet.rules {
                Self::collect_breakpoints_from_rule(rule, &mut breakpoints);
            }
        }
        breakpoints
    }

    fn collect_breakpoints_from_rule(
        rule: &CssRule,
        breakpoints: &mut Vec<motarjim_ir::BreakpointRange>,
    ) {
        match rule {
            CssRule::Media(media_rule) => {
                let range = Self::extract_breakpoint_range(&media_rule.query);
                if let Some(bp) = range {
                    if !breakpoints.contains(&bp) {
                        breakpoints.push(bp);
                    }
                }
                for nested in &media_rule.rules {
                    Self::collect_breakpoints_from_rule(nested, breakpoints);
                }
            }
            CssRule::Supports(supports_rule) => {
                for nested in &supports_rule.rules {
                    Self::collect_breakpoints_from_rule(nested, breakpoints);
                }
            }
            _ => {}
        }
    }

    /// Extract a [`BreakpointRange`] from a media query's conditions.
    fn extract_breakpoint_range(query: &MediaQuery) -> Option<motarjim_ir::BreakpointRange> {
        let mut min_width: Option<u32> = None;
        let mut max_width: Option<u32> = None;

        for cond in &query.conditions {
            match cond {
                MediaCondition::MinWidth(px) => {
                    if let Some(val) = parse_px_value(px) {
                        min_width = Some(val as u32);
                    }
                }
                MediaCondition::MaxWidth(px) => {
                    if let Some(val) = parse_px_value(px) {
                        max_width = Some(val as u32);
                    }
                }
                MediaCondition::And(conds) => {
                    for c in conds {
                        match c {
                            MediaCondition::MinWidth(px) => {
                                if let Some(val) = parse_px_value(px) {
                                    min_width = Some(val as u32);
                                }
                            }
                            MediaCondition::MaxWidth(px) => {
                                if let Some(val) = parse_px_value(px) {
                                    max_width = Some(val as u32);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                MediaCondition::Feature { name, value: Some(val) } => {
                    match name.as_str() {
                        "min-width" => {
                            if let Some(v) = parse_px_value(val) {
                                min_width = Some(v as u32);
                            }
                        }
                        "max-width" => {
                            if let Some(v) = parse_px_value(val) {
                                max_width = Some(v as u32);
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        if min_width.is_some() || max_width.is_some() {
            Some(motarjim_ir::BreakpointRange::new(min_width, max_width))
        } else {
            None
        }
    }

    /// Collect all `@keyframes` rules from all registered stylesheets.
    ///
    /// Returns a map of animation name → `KeyframesRule`.
    #[must_use]
    pub fn collect_keyframes(&self) -> std::collections::HashMap<SmolStr, motarjim_ast::css::KeyframesRule> {
        let mut keyframes = std::collections::HashMap::new();
        for sheet in &self.stylesheets {
            for rule in &sheet.rules {
                Self::collect_keyframes_from_rule(rule, &mut keyframes);
            }
        }
        keyframes
    }

    fn collect_keyframes_from_rule(
        rule: &CssRule,
        keyframes: &mut std::collections::HashMap<SmolStr, motarjim_ast::css::KeyframesRule>,
    ) {
        match rule {
            CssRule::Keyframes(kr) => {
                keyframes.insert(kr.name.clone(), kr.clone());
            }
            CssRule::Media(media_rule) => {
                for nested in &media_rule.rules {
                    Self::collect_keyframes_from_rule(nested, keyframes);
                }
            }
            CssRule::Supports(supports_rule) => {
                for nested in &supports_rule.rules {
                    Self::collect_keyframes_from_rule(nested, keyframes);
                }
            }
            _ => {}
        }
    }
}

impl Default for StyleResolver {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
