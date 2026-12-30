//! Mid-Level Intermediate Representation (MIR).
//!
//! MIR normalizes the HIR tree into an arena-allocated, layout-resolved
//! representation suitable for target-independent optimization passes
//! (dead-node elimination, wrapper collapsing, style normalization, etc.).

use std::collections::HashMap;

use smallvec::SmallVec;
use smol_str::SmolStr;

use crate::arena::{Arena, ArenaKey};
use crate::hir::{EventHandler, IrTree, LayoutIr, SemanticIr, TextDirection};

/// Handle to a node in a [`MirModule`].
pub type MirNodeId = ArenaKey<MirNode>;

/// Normalized semantic widget kind in MIR.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub enum MirKind {
    /// Root container.
    Root,
    /// Layout container (flex/grid/stack/scroll/etc.).
    Container,
    /// Static or styled text node.
    Text(String),
    /// Heading text with level (1–6).
    Heading {
        /// Heading level (1–6).
        level: u32,
        /// Optional heading text content.
        text: Option<String>,
    },
    /// Interactive button.
    Button,
    /// Image widget.
    Image,
    /// Text input widget.
    Input,
    /// List container.
    List {
        /// Whether the list should be lazily virtualized.
        lazy: bool,
    },
    /// Navigation bar or container.
    Navigation,
    /// Visual divider.
    Divider,
    /// Custom semantic widget.
    Custom(SmolStr),
}

/// Normalized layout box strategy in MIR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub enum MirLayout {
    /// Horizontal flex row.
    Row,
    /// Vertical flex column.
    Column,
    /// 2D CSS Grid.
    Grid,
    /// Layered Z-axis stack.
    ZStack,
    /// Scrollable viewport.
    Scroll,
    /// Virtualized lazy list.
    LazyList,
    /// Inline flow.
    Inline,
    /// Block stack flow.
    Block,
    /// Positioned overlay.
    Absolute,
    /// Non-rendered (`display: none`).
    Hidden,
}

/// A single node in the MIR arena.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct MirNode {
    /// Original HIR node ID (for source/diagnostic mapping).
    pub hir_id: motarjim_ast_html::NodeId,
    /// Normalized widget kind.
    pub kind: MirKind,
    /// Normalized layout strategy.
    pub layout: MirLayout,
    /// Resolved computed style.
    pub style: motarjim_ast_html::ComputedStyle,
    /// Ordered child MIR node IDs.
    pub children: SmallVec<[MirNodeId; 4]>,
    /// Parent MIR node ID, if not root.
    pub parent: Option<MirNodeId>,
    /// Attached event handlers.
    pub events: Vec<EventHandler>,
    /// Inherited text direction.
    pub text_direction: Option<TextDirection>,
}

/// An arena-backed MIR module produced by lowering an [`IrTree`].
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct MirModule {
    /// Arena owning all MIR nodes.
    pub nodes: Arena<MirNode>,
    /// Root node key, if the module is non-empty.
    pub root: Option<MirNodeId>,
}

impl MirModule {
    /// Creates an empty MIR module.
    #[must_use]
    pub fn new() -> Self {
        Self {
            nodes: Arena::new(),
            root: None,
        }
    }

    /// Lowers a High-Level [`IrTree`] into a normalized [`MirModule`] in O(N) time.
    #[must_use]
    pub fn from_hir(tree: &IrTree) -> Self {
        let mut nodes = Arena::with_capacity(tree.nodes.len());
        let mut id_map: HashMap<motarjim_ast_html::NodeId, MirNodeId> =
            HashMap::with_capacity(tree.nodes.len());

        // Pass 1: allocate all MIR nodes in the arena.
        for hir_node in &tree.nodes {
            let kind = lower_semantic(&hir_node.semantic, hir_node.text.as_deref());
            let layout = lower_layout(&hir_node.layout);
            let key = nodes.insert(MirNode {
                hir_id: hir_node.id,
                kind,
                layout,
                style: hir_node.computed_style.clone(),
                children: SmallVec::new(),
                parent: None,
                events: hir_node.events.clone(),
                text_direction: hir_node.text_direction,
            });
            id_map.insert(hir_node.id, key);
        }

        // Pass 2: wire parent and child edges using arena keys.
        for hir_node in &tree.nodes {
            let Some(&mir_id) = id_map.get(&hir_node.id) else {
                continue;
            };
            let parent = hir_node.parent.and_then(|p| id_map.get(&p).copied());
            let children: SmallVec<[MirNodeId; 4]> = hir_node
                .children
                .iter()
                .filter_map(|c| id_map.get(c).copied())
                .collect();

            if let Some(node) = nodes.get_mut(mir_id) {
                node.parent = parent;
                node.children = children;
            }
        }

        let root = id_map.get(&tree.root_id).copied();
        Self { nodes, root }
    }

    /// Returns the number of live MIR nodes.
    #[must_use]
    #[inline]
    pub const fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns `true` if the module has no nodes.
    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

impl Default for MirModule {
    fn default() -> Self {
        Self::new()
    }
}

fn lower_semantic(semantic: &SemanticIr, text: Option<&str>) -> MirKind {
    match semantic {
        SemanticIr::Root => MirKind::Root,
        SemanticIr::Text | SemanticIr::Paragraph => MirKind::Text(text.unwrap_or_default().to_string()),
        SemanticIr::Heading { level } => MirKind::Heading {
            level: *level,
            text: text.map(ToOwned::to_owned),
        },
        SemanticIr::Button | SemanticIr::IconButton => MirKind::Button,
        SemanticIr::Image | SemanticIr::Avatar => MirKind::Image,
        SemanticIr::Input | SemanticIr::TextArea | SemanticIr::Select => MirKind::Input,
        SemanticIr::List => MirKind::List { lazy: false },
        SemanticIr::LazyList => MirKind::List { lazy: true },
        SemanticIr::Navigation | SemanticIr::NavigationBar => MirKind::Navigation,
        SemanticIr::Divider => MirKind::Divider,
        SemanticIr::Custom(name) => MirKind::Custom(name.clone()),
        _ => MirKind::Container,
    }
}

const fn lower_layout(layout: &LayoutIr) -> MirLayout {
    match layout {
        LayoutIr::FlexRow => MirLayout::Row,
        LayoutIr::FlexColumn => MirLayout::Column,
        LayoutIr::Grid => MirLayout::Grid,
        LayoutIr::ZStack => MirLayout::ZStack,
        LayoutIr::Scroll => MirLayout::Scroll,
        LayoutIr::LazyList => MirLayout::LazyList,
        LayoutIr::Inline | LayoutIr::InlineBlock => MirLayout::Inline,
        LayoutIr::Absolute | LayoutIr::Fixed | LayoutIr::Sticky => MirLayout::Absolute,
        LayoutIr::None => MirLayout::Hidden,
        LayoutIr::Stack | LayoutIr::Relative | LayoutIr::Static | LayoutIr::Flow | LayoutIr::Table => {
            MirLayout::Block
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::{IrNode, TargetIr};
    use motarjim_ast_html::{ComputedStyle, NodeId};

    #[test]
    fn lower_hir_to_mir_preserves_hierarchy() {
        let mut root = IrNode {
            id: NodeId(0),
            semantic: SemanticIr::Root,
            layout: LayoutIr::FlexColumn,
            target: TargetIr::Generic {
                platform: SmolStr::new_inline("flutter"),
                node: SmolStr::new_inline("Column"),
            },
            computed_style: ComputedStyle::default(),
            children: SmallVec::from_slice(&[NodeId(1)]),
            parent: None,
            text: None,
            responsive: Vec::new(),
            events: Vec::new(),
            text_direction: None,
        };
        let child = IrNode {
            id: NodeId(1),
            semantic: SemanticIr::Heading { level: 1 },
            layout: LayoutIr::Static,
            target: TargetIr::Generic {
                platform: SmolStr::new_inline("flutter"),
                node: SmolStr::new_inline("Text"),
            },
            computed_style: ComputedStyle::default(),
            children: SmallVec::new(),
            parent: Some(NodeId(0)),
            text: Some("Hello".to_string()),
            responsive: Vec::new(),
            events: Vec::new(),
            text_direction: None,
        };
        root.children = SmallVec::from_slice(&[NodeId(1)]);

        let tree = IrTree {
            nodes: vec![root, child],
            root_id: NodeId(0),
            target_hints: Vec::new(),
        };

        let mir = MirModule::from_hir(&tree);
        assert_eq!(mir.len(), 2);
        let root_id = mir.root.unwrap();
        let root_node = mir.nodes.get(root_id).unwrap();
        assert_eq!(root_node.layout, MirLayout::Column);
        assert_eq!(root_node.children.len(), 1);
        let child_node = mir.nodes.get(root_node.children[0]).unwrap();
        assert_eq!(child_node.parent, Some(root_id));
        assert_eq!(
            child_node.kind,
            MirKind::Heading {
                level: 1,
                text: Some("Hello".to_string())
            }
        );
    }
}
