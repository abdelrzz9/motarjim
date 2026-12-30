//! High-Level Intermediate Representation (HIR).
//!
//! Represents the semantic, layout, responsive, and target-hint tree directly
//! lowered from HTML/CSS ASTs.

/// Core HIR node and tree definitions.
pub mod ir;
/// Responsive breakpoint and layout variant types.
pub mod layout;

pub use ir::{
    EventHandler, HintType, IrNode, IrTree, LayoutIr, SemanticIr, TargetHint, TargetIr,
    TextDirection,
};
pub use layout::{BreakpointCategory, BreakpointRange, ResponsiveVariant};
