//! Structural validation for HIR (`IrTree`) and MIR (`MirModule`).

use std::collections::{HashMap, HashSet};

use motarjim_ast_html::NodeId;
use motarjim_diag::DiagnosticBag;

use crate::hir::{IrTree, SemanticIr};
use crate::mir::{MirModule, MirNodeId};

/// Validates an [`IrTree`] or [`MirModule`] for structural integrity.
///
/// Checks for:
/// - Duplicate node IDs
/// - Orphan nodes (non-root nodes without a parent)
/// - Invalid parent references
/// - Cycles in the parent-child graph (in O(N) time)
/// - Invalid heading levels (outside 1–6)
#[derive(Debug, Clone)]
pub struct IrValidator;

impl IrValidator {
    /// Creates a new IR validator.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Validates the given [`IrTree`] in O(N) time and emits diagnostics for any violations.
    pub fn validate(&self, tree: &IrTree, diagnostics: &mut DiagnosticBag) {
        // 1. Check for duplicate node IDs and build O(1) parent lookup table in one pass.
        let mut parent_map: HashMap<NodeId, Option<NodeId>> =
            HashMap::with_capacity(tree.nodes.len());
        for node in &tree.nodes {
            if parent_map.insert(node.id, node.parent).is_some() {
                diagnostics.push_warning(
                    motarjim_diag::codes::IR_HEADING_LEVEL_INVALID,
                    format!("Duplicate IR node ID: {}", node.id.0),
                );
            }
        }

        // 2. Check root parent, orphans, invalid parent references, and heading levels.
        for node in &tree.nodes {
            if node.id == tree.root_id {
                if node.parent.is_some() {
                    diagnostics.push_warning(
                        motarjim_diag::codes::IR_HEADING_LEVEL_INVALID,
                        format!("Root node {} has a parent reference", node.id.0),
                    );
                }
            } else if let Some(parent_id) = node.parent {
                if !parent_map.contains_key(&parent_id) {
                    diagnostics.push_warning(
                        motarjim_diag::codes::IR_HEADING_LEVEL_INVALID,
                        format!(
                            "Node {} references non-existent parent {}",
                            node.id.0, parent_id.0
                        ),
                    );
                }
            } else {
                diagnostics.push_warning(
                    motarjim_diag::codes::IR_HEADING_LEVEL_INVALID,
                    format!(
                        "Orphan node {} has no parent (root is {})",
                        node.id.0, tree.root_id.0
                    ),
                );
            }

            if let SemanticIr::Heading { level } = node.semantic {
                if level == 0 || level > 6 {
                    diagnostics.push_warning(
                        motarjim_diag::codes::IR_HEADING_LEVEL_INVALID,
                        format!(
                            "Invalid heading level {level} on node {}; valid range is 1–6",
                            node.id.0
                        ),
                    );
                }
            }
        }

        // 3. O(N) cycle detection following parent links with path & visited sets.
        let mut visited: HashSet<NodeId> = HashSet::with_capacity(tree.nodes.len());
        for node in &tree.nodes {
            if visited.contains(&node.id) {
                continue;
            }
            let mut path = HashSet::new();
            let mut current = Some(node.id);
            while let Some(id) = current {
                if !path.insert(id) {
                    diagnostics.push_warning(
                        motarjim_diag::codes::IR_HEADING_LEVEL_INVALID,
                        format!("Cycle detected involving node {}", id.0),
                    );
                    break;
                }
                if !visited.insert(id) {
                    break;
                }
                current = parent_map.get(&id).copied().flatten();
            }
        }
    }

    /// Validates a [`MirModule`] for arena integrity (dangling child/parent handles or cycles).
    #[must_use]
    pub fn validate_mir(&self, module: &MirModule) -> Vec<String> {
        let mut errors = Vec::new();
        if let Some(root) = module.root {
            if !module.nodes.contains(root) {
                errors.push(format!("MIR root {root:?} does not exist in arena"));
            }
        }
        for (id, node) in module.nodes.iter() {
            if let Some(parent) = node.parent {
                if !module.nodes.contains(parent) {
                    errors.push(format!("MIR node {id:?} references missing parent {parent:?}"));
                }
            }
            for &child in &node.children {
                if !module.nodes.contains(child) {
                    errors.push(format!("MIR node {id:?} references missing child {child:?}"));
                }
            }
        }
        // Check for cycles from root
        if let Some(root) = module.root {
            let mut visiting: HashSet<MirNodeId> = HashSet::new();
            let mut visited: HashSet<MirNodeId> = HashSet::new();
            fn dfs(
                module: &MirModule,
                id: MirNodeId,
                visiting: &mut HashSet<MirNodeId>,
                visited: &mut HashSet<MirNodeId>,
                errors: &mut Vec<String>,
            ) {
                if !visiting.insert(id) {
                    errors.push(format!("Cycle detected at MIR node {id:?}"));
                    return;
                }
                if visited.insert(id) {
                    if let Some(node) = module.nodes.get(id) {
                        for &child in &node.children {
                            dfs(module, child, visiting, visited, errors);
                        }
                    }
                }
                visiting.remove(&id);
            }
            dfs(module, root, &mut visiting, &mut visited, &mut errors);
        }
        errors
    }
}

impl Default for IrValidator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::{IrNode, LayoutIr, SemanticIr, TargetIr};
    use motarjim_ast_html::{ComputedStyle, NodeId};
    use smallvec::SmallVec;
    use smol_str::SmolStr;

    fn make_ir_node(
        id: u32,
        semantic: SemanticIr,
        layout: LayoutIr,
        parent: Option<u32>,
        children: &[u32],
    ) -> IrNode {
        IrNode {
            id: NodeId(id),
            semantic,
            layout,
            target: TargetIr::Generic {
                platform: SmolStr::new_inline("default"),
                node: SmolStr::new_inline("Test"),
            },
            computed_style: ComputedStyle::default(),
            children: children.iter().map(|&c| NodeId(c)).collect::<SmallVec<_>>(),
            parent: parent.map(NodeId),
            text: None,
            responsive: Vec::new(),
            events: Vec::new(),
            text_direction: None,
        }
    }

    #[test]
    fn test_valid_tree_no_diagnostics() {
        let tree = IrTree {
            nodes: vec![
                make_ir_node(0, SemanticIr::Root, LayoutIr::FlexColumn, None, &[1]),
                make_ir_node(1, SemanticIr::Button, LayoutIr::Static, Some(0), &[]),
            ],
            root_id: NodeId(0),
            target_hints: vec![],
        };
        let mut diag = DiagnosticBag::new();
        IrValidator::new().validate(&tree, &mut diag);
        assert!(diag.is_empty());
        let mir = MirModule::from_hir(&tree);
        assert!(IrValidator::new().validate_mir(&mir).is_empty());
    }

    #[test]
    fn test_duplicate_id_detected() {
        let tree = IrTree {
            nodes: vec![
                make_ir_node(0, SemanticIr::Root, LayoutIr::FlexColumn, None, &[]),
                make_ir_node(0, SemanticIr::Button, LayoutIr::Static, None, &[]),
            ],
            root_id: NodeId(0),
            target_hints: vec![],
        };
        let mut diag = DiagnosticBag::new();
        IrValidator::new().validate(&tree, &mut diag);
        assert!(!diag.is_empty());
    }

    #[test]
    fn test_orphan_detected() {
        let tree = IrTree {
            nodes: vec![
                make_ir_node(0, SemanticIr::Root, LayoutIr::FlexColumn, None, &[]),
                make_ir_node(1, SemanticIr::Button, LayoutIr::Static, None, &[]),
            ],
            root_id: NodeId(0),
            target_hints: vec![],
        };
        let mut diag = DiagnosticBag::new();
        IrValidator::new().validate(&tree, &mut diag);
        assert!(!diag.is_empty());
    }

    #[test]
    fn test_invalid_parent_detected() {
        let tree = IrTree {
            nodes: vec![
                make_ir_node(0, SemanticIr::Root, LayoutIr::FlexColumn, None, &[]),
                make_ir_node(1, SemanticIr::Button, LayoutIr::Static, Some(99), &[]),
            ],
            root_id: NodeId(0),
            target_hints: vec![],
        };
        let mut diag = DiagnosticBag::new();
        IrValidator::new().validate(&tree, &mut diag);
        assert!(!diag.is_empty());
    }

    #[test]
    fn test_cycle_detected() {
        let tree = IrTree {
            nodes: vec![
                make_ir_node(0, SemanticIr::Root, LayoutIr::FlexColumn, None, &[1]),
                make_ir_node(1, SemanticIr::Container, LayoutIr::Static, Some(2), &[2]),
                make_ir_node(2, SemanticIr::Container, LayoutIr::Static, Some(1), &[1]),
            ],
            root_id: NodeId(0),
            target_hints: vec![],
        };
        let mut diag = DiagnosticBag::new();
        IrValidator::new().validate(&tree, &mut diag);
        assert!(!diag.is_empty());
    }

    #[test]
    fn test_invalid_heading_level() {
        let tree = IrTree {
            nodes: vec![
                make_ir_node(0, SemanticIr::Root, LayoutIr::FlexColumn, None, &[1]),
                make_ir_node(
                    1,
                    SemanticIr::Heading { level: 7 },
                    LayoutIr::Static,
                    Some(0),
                    &[],
                ),
            ],
            root_id: NodeId(0),
            target_hints: vec![],
        };
        let mut diag = DiagnosticBag::new();
        IrValidator::new().validate(&tree, &mut diag);
        assert!(!diag.is_empty());
    }
}
