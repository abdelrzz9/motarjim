use crate::*;
use crate::hir::{BreakpointRange, EventHandler, TextDirection};
use std::collections::HashMap;

/// The main IR builder that converts a parsed HTML [`Document`] into an [`IrTree`].
#[derive(Debug, Clone)]
pub struct IrBuilder {
    /// Analyzer for semantic role inference.
    semantic_analyzer: SemanticAnalyzer,
    /// Inferrer for layout strategy detection.
    layout_inferrer: LayoutInferrer,
    /// Inferrer for responsive variant attachment.
    responsive_inferrer: ResponsiveInferrer,
    /// Inferrer for accessibility metadata extraction.
    accessibility_inferrer: AccessibilityInferrer,
}

impl IrBuilder {
    /// Creates a new `IrBuilder` with default inference engines.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            semantic_analyzer: SemanticAnalyzer::new(),
            layout_inferrer: LayoutInferrer::new(),
            responsive_inferrer: ResponsiveInferrer::new(),
            accessibility_inferrer: AccessibilityInferrer::new(),
        }
    }

    /// Builds an [`IrTree`] from the given parsed document and computed styles.
    ///
    /// The `breakpoints` parameter contains the breakpoint ranges extracted from
    /// `@media` rules by the CSS resolver's `collect_breakpoints()` method.
    pub fn build(
        &self,
        doc: &Document,
        styles: &HashMap<NodeId, ComputedStyle>,
        diagnostics: &mut DiagnosticBag,
        breakpoints: &[BreakpointRange],
    ) -> IrTree {
        let mut ir_nodes: Vec<IrNode> = Vec::with_capacity(doc.nodes.len());
        let mut target_hints: Vec<TargetHint> = Vec::new();

        // Build ID → NodeId map for aria-labelledby resolution
        let id_map: HashMap<String, NodeId> = {
            let mut map = HashMap::new();
            for node in &doc.nodes {
                if let Some(ref element) = node.element {
                    if let Some(id) = element.get_attribute("id") {
                        map.insert(id.to_string(), node.id);
                    }
                }
            }
            map
        };

        for html_node in &doc.nodes {
            let mut computed_style = styles.get(&html_node.id).cloned().unwrap_or_default();
            let is_non_visual = html_node.element.as_ref().is_some_and(|el| {
                let tag = el.tag_name.as_str();
                tag.eq_ignore_ascii_case("head")
                    || tag.eq_ignore_ascii_case("meta")
                    || tag.eq_ignore_ascii_case("title")
                    || tag.eq_ignore_ascii_case("style")
                    || tag.eq_ignore_ascii_case("script")
                    || tag.eq_ignore_ascii_case("link")
                    || tag.eq_ignore_ascii_case("noscript")
                    || tag.eq_ignore_ascii_case("base")
                    || tag.eq_ignore_ascii_case("template")
            });
            if is_non_visual {
                computed_style.display = DisplayType::None;
            }

            let semantic = self.semantic_analyzer.infer(html_node);
            let layout = if is_non_visual {
                LayoutIr::None
            } else {
                self.layout_inferrer.infer(&computed_style)
            };
            let responsive = self.responsive_inferrer.infer(html_node, &computed_style, breakpoints);
            let accessibility = self.accessibility_inferrer.infer(html_node, doc, &id_map);

            // Check for unresolvable aria-labelledby references
            if let Some(ref element) = html_node.element {
                if let Some(labelledby) = element.get_attribute("aria-labelledby") {
                    if !id_map.contains_key(labelledby) {
                        diagnostics.push_warning(
                            motarjim_diag::codes::IR_ARIA_LABELLEDBY_UNRESOLVED,
                            format!(
                                "aria-labelledby references '{labelledby}' but no element with this id exists"
                            ),
                        );
                    }
                }
            }

            for variant in &responsive {
                let hint_value = format!(
                    "breakpoint={}:{}",
                    variant.breakpoint.classify(),
                    variant
                        .style_override
                        .iter()
                        .map(|(k, v)| format!("{k}:{v}"))
                        .collect::<Vec<_>>()
                        .join(",")
                );
                target_hints.push(TargetHint {
                    target: SmolStr::new_inline("responsive"),
                    hint_type: HintType::Property,
                    value: hint_value,
                });
            }

            if accessibility.label.is_some() || accessibility.role.is_some() {
                let a11y_val = format!(
                    "label={},role={}",
                    accessibility.label.as_deref().unwrap_or(""),
                    accessibility.role.as_deref().unwrap_or(""),
                );
                target_hints.push(TargetHint {
                    target: SmolStr::new_inline("accessibility"),
                    hint_type: HintType::Property,
                    value: a11y_val,
                });
            }

            // Emit diagnostic for unknown/custom semantic roles (ignore non-visual metadata tags)
            if !is_non_visual {
                if let SemanticIr::Custom(ref name) = semantic {
                    diagnostics.push_warning(
                        motarjim_diag::codes::IR_UNKNOWN_ELEMENT,
                        format!("Unknown semantic role '{name}' for element"),
                    );
                }
            }

            // Emit diagnostic for invalid heading levels (HTML only defines h1-h6)
            if let SemanticIr::Heading { level } = semantic {
                if level > 6 {
                    diagnostics.push_warning(
                        motarjim_diag::codes::IR_HEADING_LEVEL_INVALID,
                        format!("Heading level {level} is invalid; HTML defines h1-h6 only"),
                    );
                }
            }

            // Detect text direction from dir attribute (zero-allocation case-insensitive)
            let text_direction = html_node.element.as_ref().and_then(|element| {
                element.get_attribute("dir").and_then(|dir| {
                    let trimmed = dir.trim();
                    if trimmed.eq_ignore_ascii_case("ltr") {
                        Some(TextDirection::Ltr)
                    } else if trimmed.eq_ignore_ascii_case("rtl") {
                        Some(TextDirection::Rtl)
                    } else if trimmed.eq_ignore_ascii_case("auto") {
                        Some(TextDirection::Auto)
                    } else {
                        None
                    }
                })
            });

            // Extract DOM event handler attributes (fast-path skip non-`on*` attrs with zero allocs)
            let events: Vec<EventHandler> = html_node
                .element
                .as_ref()
                .map(|element| {
                    element
                        .attributes
                        .iter()
                        .filter_map(|attr| {
                            let bytes = attr.name.as_bytes();
                            if bytes.len() <= 2 || !bytes[..2].eq_ignore_ascii_case(b"on") {
                                return None;
                            }
                            let rest = &attr.name.as_str()[2..];
                            let event_type = if rest.bytes().any(|b| b.is_ascii_uppercase()) {
                                SmolStr::new(rest.to_ascii_lowercase())
                            } else {
                                SmolStr::new(rest)
                            };
                            let trimmed_val = attr.value.trim();
                            Some(EventHandler {
                                event_type,
                                source_span: html_node.id,
                                js_binding: if trimmed_val.is_empty() {
                                    None
                                } else {
                                    Some(SmolStr::new(trimmed_val))
                                },
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();

            ir_nodes.push(IrNode {
                id: html_node.id,
                target: Self::infer_target(&semantic, &layout),
                semantic,
                layout,
                computed_style,
                children: html_node.children.clone(),
                parent: html_node.parent,
                text: html_node.value.clone(),
                responsive,
                events,
                text_direction,
            });
        }

        // Propagate inherited text_direction from ancestors to descendants without explicit dir.
        Self::propagate_text_direction(&mut ir_nodes, doc.root_id);

        // Post-processing: promote tree-aware layout variants (ZStack, LazyList)
        self.layout_inferrer.promote_tree_aware(&mut ir_nodes, &doc.nodes);

        IrTree {
            nodes: ir_nodes,
            root_id: doc.root_id,
            target_hints,
        }
    }

    /// Propagates `text_direction` top-down from parents to children that have `None`.
    fn propagate_text_direction(nodes: &mut [IrNode], root_id: NodeId) {
        let index: HashMap<NodeId, usize> =
            nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
        let mut stack: Vec<(NodeId, Option<TextDirection>)> = vec![(root_id, None)];

        while let Some((id, inherited)) = stack.pop() {
            let Some(&idx) = index.get(&id) else {
                continue;
            };
            let effective = nodes[idx].text_direction.or(inherited);
            nodes[idx].text_direction = effective;
            let children = nodes[idx].children.clone();
            for child_id in children {
                stack.push((child_id, effective));
            }
        }
    }

    /// Infers the target-specific IR for a node based on its semantic role and layout.
    #[must_use]
    fn infer_target(semantic: &SemanticIr, layout: &LayoutIr) -> TargetIr {
        let widget_name: &str = match semantic {
            SemanticIr::Root => "Root",
            SemanticIr::Navigation => "NavigationView",
            SemanticIr::NavigationBar => "AppBar",
            SemanticIr::HeroSection => "HeroSection",
            SemanticIr::Card => "Card",
            SemanticIr::Button => "Button",
            SemanticIr::Text => "Text",
            SemanticIr::Heading { .. } => "Heading",
            SemanticIr::Paragraph => "Paragraph",
            SemanticIr::Image => "Image",
            SemanticIr::Icon => "Icon",
            SemanticIr::Input => "TextField",
            SemanticIr::TextArea => "TextArea",
            SemanticIr::Select => "Dropdown",
            SemanticIr::Checkbox => "Checkbox",
            SemanticIr::Radio => "RadioButton",
            SemanticIr::Form => "Form",
            SemanticIr::List => "List",
            SemanticIr::ListItem => "ListItem",
            SemanticIr::Table => "Table",
            SemanticIr::TableRow => "TableRow",
            SemanticIr::TableCell => "TableCell",
            SemanticIr::Section => "Section",
            SemanticIr::Article => "Article",
            SemanticIr::Aside => "Sidebar",
            SemanticIr::Footer => "Footer",
            SemanticIr::Header => "Header",
            SemanticIr::Main => "MainContent",
            SemanticIr::Dialog => "Dialog",
            SemanticIr::Tooltip => "Tooltip",
            SemanticIr::Badge => "Badge",
            SemanticIr::Divider => "Divider",
            SemanticIr::Spacer => "Spacer",
            SemanticIr::Container => match layout {
                LayoutIr::FlexRow => "Row",
                LayoutIr::FlexColumn => "Column",
                LayoutIr::Grid => "Grid",
                LayoutIr::Scroll => "ScrollView",
                _ => "Container",
            },
            SemanticIr::Grid => "Grid",
            SemanticIr::Flex => "Flex",
            SemanticIr::Column => "Column",
            SemanticIr::Row => "Row",
            SemanticIr::Stack => "Stack",
            SemanticIr::Scroll => "ScrollView",
            SemanticIr::LazyList => "LazyList",
            SemanticIr::IconButton => "IconButton",
            SemanticIr::Chip => "Chip",
            SemanticIr::Avatar => "Avatar",
            SemanticIr::Progress => "ProgressIndicator",
            SemanticIr::Skeleton => "Skeleton",
            SemanticIr::Custom(name) => name.as_str(),
        };

        TargetIr::Generic {
            platform: SmolStr::new_inline("default"),
            node: SmolStr::from(widget_name),
        }
    }
}

impl Default for IrBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod builder_extra_tests {
    use super::*;
    use motarjim_ast_html::Attribute;
    use smallvec::SmallVec;

    #[test]
    fn extracts_event_handlers_and_propagates_text_direction() {
        let mut doc = Document::new();
        let mut root_el = Element::new("div");
        root_el.attributes.push(Attribute::new("dir", "rtl"));

        let mut btn_el = Element::new("button");
        btn_el
            .attributes
            .push(Attribute::new("onclick", "handleClick()"));
        btn_el
            .attributes
            .push(Attribute::new("onFocus", "handleFocus()"));

        doc.nodes.push(HtmlNode {
            id: NodeId(0),
            node_type: NodeType::Element,
            element: Some(root_el),
            value: None,
            children: SmallVec::from_slice(&[NodeId(1)]),
            parent: None,
            depth: 0,
            document_type: None,
        });
        doc.nodes.push(HtmlNode {
            id: NodeId(1),
            node_type: NodeType::Element,
            element: Some(btn_el),
            value: None,
            children: SmallVec::new(),
            parent: Some(NodeId(0)),
            depth: 1,
            document_type: None,
        });
        doc.root_id = NodeId(0);

        let mut diag = DiagnosticBag::new();
        let tree = IrBuilder::new().build(&doc, &HashMap::new(), &mut diag, &[]);

        let btn = tree.nodes.iter().find(|n| n.id == NodeId(1)).unwrap();
        assert_eq!(btn.text_direction, Some(TextDirection::Rtl));
        assert_eq!(btn.events.len(), 2);
        assert_eq!(btn.events[0].event_type.as_str(), "click");
        assert_eq!(btn.events[0].js_binding.as_deref(), Some("handleClick()"));
        assert_eq!(btn.events[1].event_type.as_str(), "focus");
    }

    #[test]
    fn non_visual_metadata_elements_are_marked_hidden() {
        let mut doc = Document::new();
        doc.nodes.push(HtmlNode {
            id: NodeId(0),
            node_type: NodeType::Document,
            element: None,
            value: None,
            children: SmallVec::from_slice(&[NodeId(1), NodeId(2)]),
            parent: None,
            depth: 0,
            document_type: None,
        });
        doc.nodes.push(HtmlNode {
            id: NodeId(1),
            node_type: NodeType::Element,
            element: Some(Element::new("style")),
            value: None,
            children: SmallVec::new(),
            parent: Some(NodeId(0)),
            depth: 1,
            document_type: None,
        });
        doc.nodes.push(HtmlNode {
            id: NodeId(2),
            node_type: NodeType::Element,
            element: Some(Element::new("script")),
            value: None,
            children: SmallVec::new(),
            parent: Some(NodeId(0)),
            depth: 1,
            document_type: None,
        });
        doc.root_id = NodeId(0);

        let mut diag = DiagnosticBag::new();
        let tree = IrBuilder::new().build(&doc, &HashMap::new(), &mut diag, &[]);
        assert!(diag.is_empty(), "non-visual metadata tags should not emit unknown-element warnings");
        let style_node = tree.nodes.iter().find(|n| n.id == NodeId(1)).unwrap();
        assert_eq!(style_node.layout, LayoutIr::None);
        assert_eq!(style_node.computed_style.display, DisplayType::None);
    }
}
