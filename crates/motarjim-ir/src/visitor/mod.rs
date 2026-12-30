//! Visitor traits and traversal utilities for HIR and MIR trees.

use std::collections::HashMap;

use motarjim_ast_html::NodeId;

use crate::hir::{IrNode, IrTree};
use crate::mir::{MirModule, MirNode, MirNodeId};

/// Read-only visitor for [`IrTree`] nodes.
pub trait IrVisitor {
    /// Called before visiting a node's children. Return `false` to skip children.
    fn enter_node(&mut self, _node: &IrNode) -> bool {
        true
    }

    /// Called after visiting a node's children.
    fn exit_node(&mut self, _node: &IrNode) {}
}

/// Mutable visitor for in-place [`IrTree`] transformations.
pub trait IrVisitorMut {
    /// Called for each node in the tree.
    fn visit_node_mut(&mut self, _node: &mut IrNode) {}
}

/// Walks an [`IrTree`] in pre-order / post-order starting from `tree.root_id` in O(N) time.
pub fn walk_ir_tree<V: IrVisitor>(tree: &IrTree, visitor: &mut V) {
    let index: HashMap<NodeId, usize> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id, i))
        .collect();

    fn walk<V: IrVisitor>(
        tree: &IrTree,
        index: &HashMap<NodeId, usize>,
        id: NodeId,
        visitor: &mut V,
    ) {
        let Some(&idx) = index.get(&id) else {
            return;
        };
        let node = &tree.nodes[idx];
        if visitor.enter_node(node) {
            for &child_id in &node.children {
                walk(tree, index, child_id, visitor);
            }
        }
        visitor.exit_node(node);
    }

    walk(tree, &index, tree.root_id, visitor);
}

/// Visits every node in an [`IrTree`] mutably.
pub fn walk_ir_tree_mut<V: IrVisitorMut>(tree: &mut IrTree, visitor: &mut V) {
    for node in &mut tree.nodes {
        visitor.visit_node_mut(node);
    }
}

/// Read-only visitor for [`MirModule`] nodes.
pub trait MirVisitor {
    /// Called before visiting a MIR node's children. Return `false` to skip children.
    fn enter_mir(&mut self, _id: MirNodeId, _node: &MirNode) -> bool {
        true
    }

    /// Called after visiting a MIR node's children.
    fn exit_mir(&mut self, _id: MirNodeId, _node: &MirNode) {}
}

/// Walks a [`MirModule`] starting from its root in pre-order / post-order.
pub fn walk_mir_module<V: MirVisitor>(module: &MirModule, visitor: &mut V) {
    fn walk<V: MirVisitor>(module: &MirModule, id: MirNodeId, visitor: &mut V) {
        let Some(node) = module.nodes.get(id) else {
            return;
        };
        if visitor.enter_mir(id, node) {
            for &child_id in &node.children {
                walk(module, child_id, visitor);
            }
        }
        visitor.exit_mir(id, node);
    }

    if let Some(root) = module.root {
        walk(module, root, visitor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::{LayoutIr, SemanticIr, TargetIr};
    use motarjim_ast_html::ComputedStyle;
    use smallvec::SmallVec;
    use smol_str::SmolStr;

    struct Collector(Vec<u32>);
    impl IrVisitor for Collector {
        fn enter_node(&mut self, node: &IrNode) -> bool {
            self.0.push(node.id.0);
            true
        }
    }

    #[test]
    fn walk_ir_tree_visits_in_preorder() {
        let make = |id: u32, parent: Option<u32>, children: &[u32]| IrNode {
            id: NodeId(id),
            semantic: SemanticIr::Container,
            layout: LayoutIr::Static,
            target: TargetIr::Generic {
                platform: SmolStr::new_inline("flutter"),
                node: SmolStr::new_inline("Container"),
            },
            computed_style: ComputedStyle::default(),
            children: children.iter().map(|&c| NodeId(c)).collect::<SmallVec<_>>(),
            parent: parent.map(NodeId),
            text: None,
            responsive: Vec::new(),
            events: Vec::new(),
            text_direction: None,
        };
        let tree = IrTree {
            nodes: vec![
                make(0, None, &[1, 2]),
                make(1, Some(0), &[3]),
                make(2, Some(0), &[]),
                make(3, Some(1), &[]),
            ],
            root_id: NodeId(0),
            target_hints: Vec::new(),
        };
        let mut collector = Collector(Vec::new());
        walk_ir_tree(&tree, &mut collector);
        assert_eq!(collector.0, vec![0, 1, 3, 2]);
    }
}
