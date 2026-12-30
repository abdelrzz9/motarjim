//! Low-Level Intermediate Representation (LIR).
//!
//! LIR represents concrete renderable widget instructions with flattened
//! property tables, ready for direct emission by target code generators
//! (Flutter, Jetpack Compose, SwiftUI).

use std::collections::HashMap;

use smallvec::SmallVec;
use smol_str::SmolStr;

use crate::arena::{Arena, ArenaKey};
use crate::mir::{MirKind, MirLayout, MirModule, MirNodeId};

/// Handle to a widget instruction in a [`LirProgram`].
pub type LirWidgetId = ArenaKey<LirWidget>;

/// Concrete low-level widget opcode.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub enum LirOpcode {
    /// Horizontal row container.
    Row,
    /// Vertical column container.
    Column,
    /// 2D grid container.
    Grid,
    /// Layered stack container.
    Stack,
    /// Scrollable container.
    Scroll,
    /// Virtualized list container.
    LazyList,
    /// Generic box/container.
    Box,
    /// Text leaf instruction.
    Text(String),
    /// Button leaf/container instruction.
    Button,
    /// Image leaf instruction.
    Image,
    /// Input leaf instruction.
    Input,
    /// Horizontal/vertical divider.
    Divider,
    /// Custom named widget.
    Custom(SmolStr),
}

/// A single key-value property emitted on a [`LirWidget`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct LirProp {
    /// Property key (e.g. `"padding"`, `"color"`, `"fontSize"`).
    pub key: SmolStr,
    /// Serialized property value.
    pub value: String,
}

/// A concrete widget node in a [`LirProgram`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct LirWidget {
    /// Widget opcode.
    pub opcode: LirOpcode,
    /// Ordered properties / modifiers.
    pub props: SmallVec<[LirProp; 4]>,
    /// Ordered child widget IDs.
    pub children: SmallVec<[LirWidgetId; 4]>,
}

/// Arena-backed Low-Level IR program ready for backend code emission.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct LirProgram {
    /// Arena of concrete widget instructions.
    pub widgets: Arena<LirWidget>,
    /// Entry/root widget ID.
    pub entry: Option<LirWidgetId>,
}

impl LirProgram {
    /// Creates an empty LIR program.
    #[must_use]
    pub fn new() -> Self {
        Self {
            widgets: Arena::new(),
            entry: None,
        }
    }

    /// Lowers a [`MirModule`] into a [`LirProgram`], skipping hidden (`display: none`) subtrees.
    #[must_use]
    pub fn from_mir(mir: &MirModule) -> Self {
        let mut widgets = Arena::with_capacity(mir.len());
        let mut id_map: HashMap<MirNodeId, LirWidgetId> = HashMap::with_capacity(mir.len());

        // Pass 1: allocate LIR widgets for visible MIR nodes.
        for (mir_id, mir_node) in mir.nodes.iter() {
            if mir_node.layout == MirLayout::Hidden {
                continue;
            }
            let opcode = select_opcode(&mir_node.kind, mir_node.layout);
            let mut props = SmallVec::new();
            if let Some(ref color) = mir_node.style.color {
                props.push(LirProp {
                    key: SmolStr::new_inline("color"),
                    value: color.clone(),
                });
            }
            if let Some(ref font_size) = mir_node.style.font_size {
                props.push(LirProp {
                    key: SmolStr::new_inline("fontSize"),
                    value: font_size.clone(),
                });
            }
            if let Some(ref gap) = mir_node.style.gap {
                props.push(LirProp {
                    key: SmolStr::new_inline("gap"),
                    value: gap.clone(),
                });
            }
            let lir_id = widgets.insert(LirWidget {
                opcode,
                props,
                children: SmallVec::new(),
            });
            id_map.insert(mir_id, lir_id);
        }

        // Pass 2: wire child lists.
        for (mir_id, mir_node) in mir.nodes.iter() {
            let Some(&lir_id) = id_map.get(&mir_id) else {
                continue;
            };
            let children: SmallVec<[LirWidgetId; 4]> = mir_node
                .children
                .iter()
                .filter_map(|c| id_map.get(c).copied())
                .collect();
            if let Some(widget) = widgets.get_mut(lir_id) {
                widget.children = children;
            }
        }

        let entry = mir.root.and_then(|r| id_map.get(&r).copied());
        Self { widgets, entry }
    }

    /// Returns the number of widgets in the LIR program.
    #[must_use]
    #[inline]
    pub const fn len(&self) -> usize {
        self.widgets.len()
    }

    /// Returns `true` if the LIR program has no widgets.
    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.widgets.is_empty()
    }
}

impl Default for LirProgram {
    fn default() -> Self {
        Self::new()
    }
}

fn select_opcode(kind: &MirKind, layout: MirLayout) -> LirOpcode {
    match kind {
        MirKind::Text(t) => LirOpcode::Text(t.clone()),
        MirKind::Heading { text, .. } => LirOpcode::Text(text.clone().unwrap_or_default()),
        MirKind::Button => LirOpcode::Button,
        MirKind::Image => LirOpcode::Image,
        MirKind::Input => LirOpcode::Input,
        MirKind::Divider => LirOpcode::Divider,
        MirKind::List { lazy: true } => LirOpcode::LazyList,
        MirKind::Custom(name) => LirOpcode::Custom(name.clone()),
        MirKind::Root | MirKind::Container | MirKind::List { lazy: false } | MirKind::Navigation => {
            match layout {
                MirLayout::Row => LirOpcode::Row,
                MirLayout::Column => LirOpcode::Column,
                MirLayout::Grid => LirOpcode::Grid,
                MirLayout::ZStack | MirLayout::Absolute => LirOpcode::Stack,
                MirLayout::Scroll => LirOpcode::Scroll,
                MirLayout::LazyList => LirOpcode::LazyList,
                MirLayout::Block | MirLayout::Inline | MirLayout::Hidden => LirOpcode::Box,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::{IrNode, IrTree, LayoutIr, SemanticIr, TargetIr};
    use motarjim_ast_html::{ComputedStyle, NodeId};

    #[test]
    fn mir_to_lir_prunes_hidden_nodes() {
        let root = IrNode {
            id: NodeId(0),
            semantic: SemanticIr::Root,
            layout: LayoutIr::FlexRow,
            target: TargetIr::Generic {
                platform: SmolStr::new_inline("flutter"),
                node: SmolStr::new_inline("Row"),
            },
            computed_style: ComputedStyle::default(),
            children: SmallVec::from_slice(&[NodeId(1), NodeId(2)]),
            parent: None,
            text: None,
            responsive: Vec::new(),
            events: Vec::new(),
            text_direction: None,
        };
        let visible = IrNode {
            id: NodeId(1),
            semantic: SemanticIr::Button,
            layout: LayoutIr::Static,
            target: TargetIr::Generic {
                platform: SmolStr::new_inline("flutter"),
                node: SmolStr::new_inline("ElevatedButton"),
            },
            computed_style: ComputedStyle::default(),
            children: SmallVec::new(),
            parent: Some(NodeId(0)),
            text: None,
            responsive: Vec::new(),
            events: Vec::new(),
            text_direction: None,
        };
        let hidden = IrNode {
            id: NodeId(2),
            semantic: SemanticIr::Container,
            layout: LayoutIr::None,
            target: TargetIr::Generic {
                platform: SmolStr::new_inline("flutter"),
                node: SmolStr::new_inline("SizedBox"),
            },
            computed_style: ComputedStyle::default(),
            children: SmallVec::new(),
            parent: Some(NodeId(0)),
            text: None,
            responsive: Vec::new(),
            events: Vec::new(),
            text_direction: None,
        };

        let tree = IrTree {
            nodes: vec![root, visible, hidden],
            root_id: NodeId(0),
            target_hints: Vec::new(),
        };

        let mir = MirModule::from_hir(&tree);
        let lir = LirProgram::from_mir(&mir);
        assert_eq!(lir.len(), 2);
        let entry = lir.widgets.get(lir.entry.unwrap()).unwrap();
        assert_eq!(entry.opcode, LirOpcode::Row);
        assert_eq!(entry.children.len(), 1);
    }
}
