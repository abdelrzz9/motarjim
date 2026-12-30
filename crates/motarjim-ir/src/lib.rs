//! IR builder crate for the Motarjim compiler.
//!
//! Builds the platform-independent Intermediate Representation (IR) tree
//! from parsed HTML documents and computed CSS styles. The IR tree is the
//! central data structure consumed by all code generators.
//!
//! The builder orchestrates four inference passes:
//! - **Semantic inference** ([`SemanticAnalyzer`]): Maps HTML tag names and
//!   attributes to [`SemanticIr`] roles.
//! - **Layout inference** ([`LayoutInferrer`]): Converts CSS computed styles into [`LayoutIr`] strategies.
//! - **Responsive inference** ([`ResponsiveInferrer`]): Extracts responsive breakpoint information.
//! - **Accessibility inference** ([`AccessibilityInferrer`]): Extracts ARIA attributes and implicit roles.

#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![warn(clippy::all)]
#![allow(clippy::pedantic, clippy::nursery)]

use motarjim_ast_html::{
    AccessibilityInfo, ComputedStyle, DisplayType, Document, Element, FlexDirection, HtmlNode,
    NodeId, NodeType, Overflow, PositionType,
};
use motarjim_diag::DiagnosticBag;
use smol_str::SmolStr;

/// Generational typed arena for IR nodes.
pub mod arena;
/// High-Level Intermediate Representation (HIR) types.
pub mod hir;
/// Low-Level Intermediate Representation (LIR) types and lowering.
pub mod lir;
/// Mid-Level Intermediate Representation (MIR) types and lowering.
pub mod mir;

pub use hir::{
    BreakpointCategory, BreakpointRange, EventHandler, HintType, IrNode, IrTree, LayoutIr,
    ResponsiveVariant, SemanticIr, TargetHint, TargetIr, TextDirection,
};

/// Builds an [`IrTree`] from a styled HTML document.
mod builder;
pub use builder::*;
/// Semantic role inference for IR nodes.
mod semantic;
pub use semantic::*;
/// Layout strategy inference for IR nodes.
mod layout;
pub use layout::*;
/// Responsive variant attachment for IR nodes.
mod responsive;
pub use responsive::*;
/// Accessibility metadata inference for IR nodes.
mod accessibility;
pub use accessibility::*;
/// Structural validation for IR trees and MIR modules.
pub mod validate;
pub use validate::*;
/// Visitor traits and tree walkers for HIR and MIR.
pub mod visitor;
pub use visitor::{walk_ir_tree, walk_ir_tree_mut, walk_mir_module, IrVisitor, IrVisitorMut, MirVisitor};
#[cfg(test)]
mod tests;
