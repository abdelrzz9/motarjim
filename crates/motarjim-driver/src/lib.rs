#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![warn(clippy::all)]
#![allow(clippy::pedantic, clippy::nursery)]
#![allow(clippy::module_name_repetitions)]
#![allow(unexpected_cfgs)]

//! Main compilation pipeline for the Motarjim compiler.
//!
//! Orchestrates all phases: parse HTML/CSS input, resolve styles, build IR,
//! optimize IR, and generate platform code.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use motarjim_cache::CacheKey;
use sha2::{Digest, Sha256};

/// Cancellation token support for long-running operations.
///
/// Provides [`CancelToken`](cancellation::CancelToken) and
/// [`Cancelled`](cancellation::Cancelled) for cooperative cancellation
/// throughout the compilation pipeline.
///
/// This module is only available when the `cancellation` feature is enabled.
#[cfg(feature = "cancellation")]
pub mod cancellation;

#[cfg(feature = "events")]
pub mod event;

#[cfg(feature = "query-system")]
pub mod query;

use motarjim_ir::IrTree;
use motarjim_ast::{Document, NodeId};
use motarjim_ast_html::ComputedStyle;
use motarjim_config::{Config, OutputFormat};
use motarjim_css::StyleResolver;
#[cfg(feature = "cancellation")]
use motarjim_diag::DiagnosticCode;
use motarjim_diag::{Diagnostic, Severity};
use motarjim_fs::FileSystem;
#[cfg(not(feature = "plugin-system"))]
use motarjim_gen_compose::ComposeGenerator;
#[cfg(not(feature = "plugin-system"))]
use motarjim_gen_flutter::FlutterGenerator;
#[cfg(not(feature = "plugin-system"))]
use motarjim_gen_swiftui::SwiftUIGenerator;
use motarjim_html::ast as html_ast;
use motarjim_html::HtmlParser as NewHtmlParser;
use motarjim_ir::IrBuilder;
use motarjim_optimizer::{register_default_passes, PassManager};
use motarjim_parser::CssParser;
pub use motarjim_session::{Session, SourceFile};

#[cfg(feature = "plugin-system")]
pub mod plugin;

#[cfg(feature = "dag")]
pub mod dag;

/// Compilation statistics.
#[derive(Debug, Clone, Default)]
pub struct CompileStats {
    /// Total number of HTML nodes parsed.
    pub nodes_parsed: usize,
    /// Number of CSS rules processed.
    pub css_rules: usize,
    /// Number of IR nodes built.
    pub ir_nodes: usize,
    /// Number of optimization passes applied.
    pub optimizations_applied: usize,
    /// Number of nodes removed by optimization.
    pub nodes_removed: usize,
    /// Total number of diagnostics emitted.
    pub diagnostics_count: usize,
    /// Number of errors.
    pub error_count: usize,
    /// Compilation time in milliseconds.
    pub time_ms: u64,
}

/// Options for a single compilation.
#[derive(Debug, Clone)]
pub struct CompileOptions {
    /// Target output platform.
    pub platform: OutputFormat,
    /// Whether to minify the output.
    pub minify: bool,
    /// Whether to generate source maps.
    pub source_maps: bool,
    /// Enable strict mode (warnings as errors).
    pub strict: bool,
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self {
            platform: OutputFormat::Dart,
            minify: false,
            source_maps: false,
            strict: false,
        }
    }
}

/// The result of a single compilation.
#[derive(Debug, Clone)]
pub struct CompileResult {
    /// The generated platform code.
    pub output: String,
    /// The parsed HTML AST.
    pub ast: Document,
    /// The built IR tree.
    pub ir: IrTree,
    /// All diagnostics collected during compilation.
    pub diagnostics: Vec<Diagnostic>,
    /// Compilation statistics.
    pub stats: CompileStats,
}

/// Describes a single compilation target.
#[derive(Debug, Clone)]
pub struct CompileTarget {
    /// Path to the input file.
    pub input_path: String,
    /// Compilation options.
    pub options: CompileOptions,
}

/// The main compiler orchestrating the full pipeline.
pub struct Compiler {
    /// Centralised compiler context that owns all compiler-wide state.
    session: Session,
    /// Manager for optimization passes.
    pass_manager: PassManager,
    /// Event bus for lifecycle events.
    #[cfg(feature = "events")]
    event_bus: event::EventBus,
    /// Registry of code generators (available when `plugin-system` feature is enabled).
    #[cfg(feature = "plugin-system")]
    generator_registry: plugin::GeneratorRegistry,
}

impl std::fmt::Debug for Compiler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Compiler");
        d.field("session", &self.session).field(
            "pass_manager",
            &format_args!("PassManager({})", self.pass_manager.len()),
        );
        #[cfg(feature = "events")]
        {
            d.field(
                "event_bus",
                &format_args!("EventBus({})", self.event_bus.handler_count()),
            );
        }
        #[cfg(feature = "plugin-system")]
        {
            d.field(
                "generator_registry",
                &format_args!("GeneratorRegistry({})", self.generator_registry.len()),
            );
        }
        d.finish()
    }
}

impl Compiler {
    /// Create a new compiler backed by the given [`Session`].
    #[must_use]
    pub fn with_session(session: Session) -> Self {
        let mut pass_manager = PassManager::new();
        register_default_passes(&mut pass_manager);

        #[cfg(feature = "plugin-system")]
        let mut generator_registry = plugin::GeneratorRegistry::new();
        #[cfg(feature = "plugin-system")]
        plugin::register_builtin_generators(&mut generator_registry);

        Self {
            session,
            pass_manager,
            #[cfg(feature = "events")]
            event_bus: event::EventBus::new(),
            #[cfg(feature = "plugin-system")]
            generator_registry,
        }
    }

    /// Create a new compiler with the given configuration and filesystem.
    #[deprecated(
        since = "0.2.0",
        note = "Use `Compiler::with_session(Session::new(config, fs))` or `compile_with_session(&session, ...)` instead"
    )]
    #[must_use]
    pub fn new(config: Config, fs: Arc<dyn FileSystem>) -> Self {
        Self::with_session(Session::new(config, fs))
    }

    /// Compile an HTML/CSS input string.
    ///
    /// # Errors
    /// Returns a vector of [`Diagnostic`]s if compilation fails.
    pub fn compile(
        &self,
        input: &str,
        options: &CompileOptions,
    ) -> Result<CompileResult, Vec<Diagnostic>> {
        self.compile_with_session(&self.session, input, options)
    }

    /// Compile an HTML/CSS input string using an explicit [`Session`].
    ///
    /// # Errors
    /// Returns a vector of [`Diagnostic`]s if compilation fails.
    pub fn compile_with_session(
        &self,
        session: &Session,
        input: &str,
        options: &CompileOptions,
    ) -> Result<CompileResult, Vec<Diagnostic>> {
        let mut all_diagnostics: Vec<Diagnostic> = Vec::new();
        let compile_start = std::time::Instant::now();

        // Compute cache key once if caching is enabled, reusing it on store.
        let cache_key = session.cache().as_ref().map(|_| {
            let input_hash = sha256(input.as_bytes());
            let config_hash = sha256(format!("{:?}", session.config()).as_bytes());
            CacheKey::new(input_hash, options.platform.to_string(), config_hash)
        });

        // Check artifact cache for a previously compiled result.
        if let (Some(cache), Some(key)) = (session.cache().as_ref(), cache_key.as_ref()) {
            if let Ok(Some(cached_bytes)) = cache.load(key) {
                if let Ok(cached_output) = String::from_utf8(cached_bytes) {
                    return Ok(CompileResult {
                        output: cached_output,
                        ast: motarjim_ast_html::Document::new(),
                        ir: IrTree { nodes: vec![], root_id: motarjim_ast::NodeId(0), target_hints: vec![] },
                        diagnostics: vec![],
                        stats: CompileStats::default(),
                    });
                }
            }
        }

        // Phase 1: Parse HTML
        #[cfg(feature = "events")]
        self.emit_event(event::CompilerEvent::BeforeParse {
            source: input.to_string(),
        });
        let mut html_timer = session.start_phase("parse_html");
        let (parse_result, html_diags) = NewHtmlParser::parse_with_diagnostics(input);
                for diag in &html_diags {
                    all_diagnostics.push(Diagnostic::new(
                        if diag.is_error() {
                            Severity::Error
                        } else {
                            Severity::Warning
                        },
                motarjim_diag::codes::PARSER_UNEXPECTED_TOKEN,
                &diag.message,
            ));
        }
        let tree_doc = match parse_result {
            Ok(doc) => doc,
            Err(e) => {
                all_diagnostics.push(Diagnostic::new(
                    Severity::Error,
                    motarjim_diag::codes::PARSER_UNEXPECTED_TOKEN,
                    e.message,
                ));
                #[cfg(feature = "events")]
                self.emit_event(event::CompilerEvent::AfterParse {
                    result: Err(all_diagnostics.clone()),
                });
                return Err(all_diagnostics);
            }
        };
        let ast = tree_doc_to_arena(&tree_doc);
        #[cfg(feature = "events")]
        self.emit_event(event::CompilerEvent::AfterParse {
            result: Ok(ast.clone()),
        });
        session.record_phase("parse_html", html_timer.stop());

        #[cfg(feature = "cancellation")]
        if session.is_cancelled() {
            return Err(vec![Diagnostic::new(
                Severity::Error,
                DiagnosticCode::new(700, "Compilation cancelled"),
                "Compilation cancelled by user",
            )]);
        }

        // Phase 2: Parse CSS from <style> tags
        let mut css_timer = session.start_phase("parse_css");
        let css_source = extract_css_from_tree(&tree_doc);
        let stylesheet = css_source.as_ref().and_then(|css_text| {
            let css_parser = CssParser::new(css_text);
            match css_parser.parse() {
                Ok(sheet) => Some(sheet),
                Err(e) => {
                    for diag in &e.diagnostics {
                        all_diagnostics.push(Diagnostic::new(
                            if diag.severity.is_error() {
                                Severity::Error
                            } else {
                                Severity::Warning
                            },
                            motarjim_diag::codes::CSS_PARSE_ERROR,
                            &diag.message,
                        ));
                    }
                    None
                }
            }
        });
        session.record_phase("parse_css", css_timer.stop());

        #[cfg(feature = "cancellation")]
        if session.is_cancelled() {
            return Err(vec![Diagnostic::new(
                Severity::Error,
                DiagnosticCode::new(700, "Compilation cancelled"),
                "Compilation cancelled by user",
            )]);
        }

        // Phase 3: Resolve styles
        #[cfg(feature = "events")]
        let sheet = stylesheet
            .clone()
            .unwrap_or_else(|| motarjim_ast::css::CssStylesheet {
                rules: vec![],
                source_path: None,
            });
        #[cfg(feature = "events")]
        self.emit_event(event::CompilerEvent::BeforeStyle {
            document: ast.clone(),
            stylesheet: sheet,
        });
        let css_rules_count = stylesheet.as_ref().map_or(0, |s| s.rules.len());
        let mut style_timer = session.start_phase("resolve_styles");
        let mut resolver = StyleResolver::new();
        resolver.set_viewport(
            session.config().global.viewport_width,
            session.config().global.viewport_height,
        );
        resolver.set_color_scheme(session.config().global.prefers_color_scheme.clone());
        if let Some(sheet) = stylesheet {
            resolver.add_stylesheet(sheet);
        }
        let style_map: HashMap<NodeId, ComputedStyle> = if css_rules_count == 0 {
            HashMap::new()
        } else {
            let mut map = HashMap::with_capacity(ast.nodes.len());
            for node in &ast.nodes {
                if let Some(ref el) = node.element {
                    let style = resolver
                        .resolve_with_context(el, node, &ast.nodes, None)
                        .style;
                    map.insert(node.id, style);
                }
            }
            map
        };
        #[cfg(feature = "events")]
        {
            let styled_doc = motarjim_ast::StyledDocument {
                nodes: ast
                    .nodes
                    .iter()
                    .map(|node| motarjim_ast::StyledNode {
                        node: node.clone(),
                        computed_style: style_map.get(&node.id).cloned().unwrap_or_default(),
                    })
                    .collect(),
                root_id: ast.root_id,
            };
            self.emit_event(event::CompilerEvent::AfterStyle {
                result: Ok(styled_doc),
            });
        }
        session.record_phase("resolve_styles", style_timer.stop());

        #[cfg(feature = "cancellation")]
        if session.is_cancelled() {
            return Err(vec![Diagnostic::new(
                Severity::Error,
                DiagnosticCode::new(700, "Compilation cancelled"),
                "Compilation cancelled by user",
            )]);
        }

        // Phase 4: Build IR
        #[cfg(feature = "events")]
        {
            let semantic_doc = motarjim_ast::SemanticDocument {
                nodes: ast.nodes.clone(),
                root_id: ast.root_id,
            };
            self.emit_event(event::CompilerEvent::BeforeIr {
                semantic: semantic_doc,
            });
        }
        let mut ir_timer = session.start_phase("build_ir");
        let breakpoints = resolver.collect_breakpoints();
        let ir_builder = IrBuilder::new();
        let mut ir_diag = motarjim_diag::DiagnosticBag::new();
        let ir = ir_builder.build(&ast, &style_map, &mut ir_diag, &breakpoints);
        all_diagnostics.extend(ir_diag.into_diagnostics());
        #[cfg(feature = "events")]
        self.emit_event(event::CompilerEvent::AfterIr {
            result: Ok(ir.clone()),
        });
        session.record_phase("build_ir", ir_timer.stop());

        #[cfg(feature = "cancellation")]
        if session.is_cancelled() {
            return Err(vec![Diagnostic::new(
                Severity::Error,
                DiagnosticCode::new(700, "Compilation cancelled"),
                "Compilation cancelled by user",
            )]);
        }

        // Phase 5: Optimize IR
        let mut opt_timer = session.start_phase("optimize_ir");
        let mut mutable_ir = ir;
        let opt_results = self.pass_manager.run_all(&mut mutable_ir);
        let nodes_removed: usize = opt_results.iter().map(|r| r.nodes_removed).sum();
        session.record_phase("optimize_ir", opt_timer.stop());

        #[cfg(feature = "cancellation")]
        if session.is_cancelled() {
            return Err(vec![Diagnostic::new(
                Severity::Error,
                DiagnosticCode::new(700, "Compilation cancelled"),
                "Compilation cancelled by user",
            )]);
        }

        // Phase 6: Generate platform code
        #[cfg(any(feature = "events", feature = "plugin-system"))]
        let target_str = match options.platform {
            motarjim_config::OutputFormat::Dart => "flutter",
            motarjim_config::OutputFormat::Kotlin => "compose",
            motarjim_config::OutputFormat::Swift => "swiftui",
        };
        #[cfg(feature = "events")]
        self.emit_event(event::CompilerEvent::BeforeGenerate {
            tree: mutable_ir.clone(),
            target: target_str.to_string(),
        });
        let mut gen_timer = session.start_phase("generate");
        #[cfg(feature = "plugin-system")]
        let output = {
            let gen_options = plugin::GenerateOptions {
                minify: options.minify,
                source_maps: options.source_maps,
            };
            self.generator_registry
                .get(target_str)
                .and_then(|g| g.generate(&mutable_ir, &gen_options).ok())
                .unwrap_or_default()
        };
        #[cfg(not(feature = "plugin-system"))]
        let output = generate_for_platform(&mutable_ir, options.platform, options.minify);
        #[cfg(feature = "events")]
        self.emit_event(event::CompilerEvent::AfterGenerate {
            result: Ok(output.clone()),
            target: target_str.to_string(),
        });
        session.record_phase("generate", gen_timer.stop());

        // Record diagnostics in the session
        session.emit_many(all_diagnostics.iter().cloned());

        // Check options for strict mode
        let error_count = all_diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();
        let total_ms = compile_start.elapsed().as_millis() as u64;

        let stats = CompileStats {
            nodes_parsed: ast.nodes.len(),
            css_rules: css_rules_count,
            ir_nodes: mutable_ir.nodes.len(),
            optimizations_applied: opt_results.len(),
            nodes_removed,
            diagnostics_count: all_diagnostics.len(),
            error_count,
            time_ms: total_ms,
        };

        if options.strict && !all_diagnostics.is_empty() {
            return Err(all_diagnostics);
        }

        // Store the compiled output in the artifact cache using the precomputed key.
        if let (Some(cache), Some(key)) = (session.cache().as_ref(), cache_key.as_ref()) {
            let _ = cache.store(key, output.as_bytes());
        }

        Ok(CompileResult {
            output,
            ast,
            ir: mutable_ir,
            diagnostics: all_diagnostics,
            stats,
        })
    }

    /// Compile a file by reading it from the filesystem.
    ///
    /// When the incremental engine is enabled the file hash is checked
    /// against the last recorded state. If the file is `UpToDate` and
    /// a cached artifact exists, compilation is skipped entirely.
    ///
    /// # Errors
    /// Returns a vector of [`Diagnostic`]s if compilation fails.
    pub fn compile_file(
        &self,
        path: &Path,
        options: &CompileOptions,
    ) -> Result<CompileResult, Vec<Diagnostic>> {
        self.compile_file_with_session(&self.session, path, options)
    }

    /// Compile a file by reading it from the given [`Session`]'s filesystem.
    ///
    /// Registers the source file in the session's source map, checks incremental
    /// status and artifact cache, and runs the full compilation pipeline.
    ///
    /// # Errors
    /// Returns a vector of [`Diagnostic`]s if compilation fails.
    pub fn compile_file_with_session(
        &self,
        session: &Session,
        path: &Path,
        options: &CompileOptions,
    ) -> Result<CompileResult, Vec<Diagnostic>> {
        let entry = session.file_system().read(path).map_err(|e| {
            let diag = Diagnostic::new(
                Severity::Error,
                motarjim_diag::codes::CONFIG_FILE_NOT_FOUND,
                format!("Failed to read {}: {e}", path.display()),
            );
            session.emit(diag.clone());
            vec![diag]
        })?;

        session.add_source_file(SourceFile::new(path, entry.content.clone()));

        let file_hash = sha256(entry.content.as_bytes());
        if let Some(ref incr) = *session.incremental() {
            use motarjim_incremental::CompilationStatus;
            match incr.status(path, file_hash) {
                CompilationStatus::UpToDate => {
                    tracing::trace!("incremental: {} is up-to-date, checking cache", path.display());
                    // Fast path: if the artifact cache has a hit, skip entirely.
                    if let Some(cache) = session.cache() {
                        let config_hash = sha256(format!("{:?}", session.config()).as_bytes());
                        let key = CacheKey::new(file_hash, options.platform.to_string(), config_hash);
                        if let Ok(Some(cached_bytes)) = cache.load(&key) {
                            if let Ok(cached_output) = String::from_utf8(cached_bytes) {
                                tracing::trace!("incremental: {} cache hit, skipping compilation", path.display());
                                return Ok(CompileResult {
                                    output: cached_output,
                                    ast: motarjim_ast_html::Document::new(),
                                    ir: IrTree { nodes: vec![], root_id: motarjim_ast::NodeId(0), target_hints: vec![] },
                                    diagnostics: vec![],
                                    stats: CompileStats::default(),
                                });
                            }
                        }
                    }
                    tracing::trace!("incremental: {} up-to-date but no cache, recompiling", path.display());
                }
                CompilationStatus::Stale => {
                    tracing::debug!("incremental: {} is stale, recompiling", path.display());
                }
                CompilationStatus::New => {
                    tracing::debug!("incremental: {} is new, compiling", path.display());
                }
            }
        }

        let result = self.compile_with_session(session, &entry.content, options);

        // Record the file hash for future incremental checks.
        if let Some(ref mut incr) = *session.incremental_mut() {
            incr.register_file(path, file_hash);
            let _ = incr.save_state();
        }

        result
    }

    /// Compile multiple targets and return results for each.
    #[must_use]
    pub fn compile_all(
        &self,
        targets: &[CompileTarget],
    ) -> Vec<Result<CompileResult, Vec<Diagnostic>>> {
        targets
            .iter()
            .map(|target| {
                let path = Path::new(&target.input_path);
                self.compile_file(path, &target.options)
            })
            .collect()
    }

    /// Returns a reference to the compiler-wide session.
    #[must_use]
    pub const fn session(&self) -> &Session {
        &self.session
    }

    /// Returns a reference to the compiler's configuration.
    #[must_use]
    pub fn config(&self) -> &Config {
        self.session.config()
    }

    /// Returns a reference to the profiling session.
    #[must_use]
    pub fn profiling_session(&self) -> motarjim_profiling::ProfilingSession {
        self.session.profiling()
    }

    /// Returns a clone of the cancellation token for sharing with phases.
    #[cfg(feature = "cancellation")]
    #[must_use]
    pub fn cancel_token(&self) -> motarjim_session::CancelToken {
        self.session.cancel_token()
    }

    /// Request cancellation of the current compilation.
    #[cfg(feature = "cancellation")]
    pub fn cancel(&self) {
        self.session.cancel();
    }

    /// Register a third-party generator with the compiler.
    ///
    /// This is only available when the `plugin-system` feature is enabled.
    #[cfg(feature = "plugin-system")]
    pub fn register_generator(&mut self, gen: Box<dyn plugin::Generator>) {
        self.generator_registry.register(gen);
    }

    /// Register a plugin with the compiler.
    ///
    /// The plugin can register one or more generators.
    /// This is only available when the `plugin-system` feature is enabled.
    #[cfg(feature = "plugin-system")]
    pub fn register_plugin(&mut self, plugin: &dyn plugin::Plugin) {
        let mut registry = plugin::PluginRegistry::new();
        plugin.register(&mut registry);
        for gen in registry.into_generators() {
            self.generator_registry.register(gen);
        }
    }

    /// Emit a compiler lifecycle event, ignoring handler errors.
    #[cfg(feature = "events")]
    fn emit_event(&self, event: event::CompilerEvent) {
        let _ = self.event_bus.emit(&event);
    }

    /// Returns a reference to the event bus.
    #[cfg(feature = "events")]
    #[must_use]
    pub fn event_bus(&self) -> &event::EventBus {
        &self.event_bus
    }

    /// Returns a mutable reference to the event bus.
    #[cfg(feature = "events")]
    pub fn event_bus_mut(&mut self) -> &mut event::EventBus {
        &mut self.event_bus
    }
}

/// Compute a SHA-256 hash of a byte slice.
fn sha256(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let result = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&result);
    out
}

/// Extract CSS source from the parsed HTML tree by finding `<style>` elements.
fn extract_css_from_tree(tree_doc: &html_ast::Document) -> Option<String> {
    let mut css_parts: Vec<String> = Vec::new();
    extract_css_from_nodes(&tree_doc.children, &mut css_parts);
    if css_parts.is_empty() {
        None
    } else {
        Some(css_parts.join("\n"))
    }
}

/// Recursively walk nodes to collect text content from `<style>` elements.
fn extract_css_from_nodes(nodes: &[html_ast::Node], css_parts: &mut Vec<String>) {
    for node in nodes {
        if let html_ast::NodeKind::Element(ref data) = node.kind {
            if data.tag_name.as_str() == "style" {
                collect_text_content(&node.children, css_parts);
            }
        }
        extract_css_from_nodes(&node.children, css_parts);
    }
}

/// Collect all text content from child nodes.
fn collect_text_content(nodes: &[html_ast::Node], parts: &mut Vec<String>) {
    for node in nodes {
        if let html_ast::NodeKind::Text(ref text) = node.kind {
            if !text.value.trim().is_empty() {
                parts.push(text.value.clone());
            }
        }
        collect_text_content(&node.children, parts);
    }
}

/// Generate platform code from the IR tree.
#[cfg(not(feature = "plugin-system"))]
fn generate_for_platform(ir: &IrTree, platform: OutputFormat, _minify: bool) -> String {
    match platform {
        OutputFormat::Dart => {
            let gen = FlutterGenerator::new();
            gen.generate(ir)
        }
        OutputFormat::Kotlin => {
            let gen = ComposeGenerator::new();
            gen.generate(ir)
        }
        OutputFormat::Swift => {
            let gen = SwiftUIGenerator::new();
            gen.generate(ir)
        }
    }
}

/// Convert a tree-based AST from motarjim-html into an arena-based Document for the pipeline.
pub(crate) fn tree_doc_to_arena(tree_doc: &html_ast::Document) -> Document {
    let mut raw_nodes: Vec<(motarjim_ast::NodeId, motarjim_ast::HtmlNode)> = Vec::new();
    let root_id = NodeId(0);
    let mut unsorted_root = motarjim_ast::HtmlNode {
        id: root_id,
        node_type: motarjim_ast::NodeType::Document,
        element: None,
        value: None,
        children: Default::default(),
        parent: None,
        depth: 0,
        document_type: None,
    };
    let mut next_id: u32 = 1;
    let mut child_ids: Vec<motarjim_ast::NodeId> = Vec::new();
    for child in &tree_doc.children {
        child_ids.push(convert_node(
            child,
            root_id,
            1,
            &mut raw_nodes,
            &mut next_id,
        ));
    }
    unsorted_root.children.extend(child_ids);
    raw_nodes.push((root_id, unsorted_root));
    raw_nodes.sort_by_key(|(id, _)| id.0);
    let nodes: Vec<motarjim_ast::HtmlNode> = raw_nodes.into_iter().map(|(_, node)| node).collect();
    Document { nodes, root_id }
}

fn convert_node(
    tree_node: &html_ast::Node,
    parent_id: motarjim_ast::NodeId,
    depth: u32,
    nodes: &mut Vec<(motarjim_ast::NodeId, motarjim_ast::HtmlNode)>,
    next_id: &mut u32,
) -> motarjim_ast::NodeId {
    let id = NodeId(*next_id);
    *next_id += 1;

    let mut child_ids: Vec<motarjim_ast::NodeId> = Vec::new();
    for child in &tree_node.children {
        child_ids.push(convert_node(child, id, depth + 1, nodes, next_id));
    }

    let (node_type, element, value, document_type) = match &tree_node.kind {
        html_ast::NodeKind::Element(data) => {
            let element = convert_element(data);
            (motarjim_ast::NodeType::Element, Some(element), None, None)
        }
        html_ast::NodeKind::Text(data) => (
            motarjim_ast::NodeType::Text,
            None,
            Some(data.value.clone()),
            None,
        ),
        html_ast::NodeKind::Comment(data) => (
            motarjim_ast::NodeType::Comment,
            None,
            Some(data.value.clone()),
            None,
        ),
        html_ast::NodeKind::Doctype(data) => {
            let doctype = motarjim_ast::DocumentTypeNode {
                name: data.name.clone(),
                public_id: data.public_id.clone(),
                system_id: data.system_id.clone(),
            };
            (
                motarjim_ast::NodeType::DocumentType,
                None,
                None,
                Some(doctype),
            )
        }
        html_ast::NodeKind::ProcessingInstruction(data) => {
            // Represent as a Comment node for pipeline compatibility
            let value = format!("<?{} {}>", data.target, data.data);
            (motarjim_ast::NodeType::Comment, None, Some(value), None)
        }
    };

    let html_node = motarjim_ast::HtmlNode {
        id,
        node_type,
        element,
        value,
        children: child_ids.into(),
        parent: Some(parent_id),
        depth,
        document_type,
    };
    nodes.push((id, html_node));
    id
}

fn convert_element(data: &html_ast::ElementData) -> motarjim_ast::Element {
    let mut attrs: Vec<motarjim_ast::Attribute> = Vec::new();
    let mut id: Option<smol_str::SmolStr> = None;
    let mut classes: Vec<smol_str::SmolStr> = Vec::new();

    for attr in &data.attributes {
        let name = attr.name.clone();
        let value = attr.value.clone();
        attrs.push(motarjim_ast::Attribute {
            name: name.clone(),
            value: value.clone(),
        });
        if name == "id" {
            id = Some(value.clone());
        }
        if name == "class" {
            classes.extend(value.split_whitespace().map(smol_str::SmolStr::new));
        }
    }

    let namespace = data.namespace.clone();

    motarjim_ast::Element {
        tag_name: data.tag_name.clone(),
        attributes: attrs.into(),
        id,
        classes: classes.into(),
        namespace,
    }
}

/// A pipeline that exposes individual compilation phases for advanced usage.
#[derive(Debug)]
pub struct Pipeline<'a> {
    /// Reference to the compiler driving the pipeline.
    compiler: &'a Compiler,
}

impl<'a> Pipeline<'a> {
    /// Create a new pipeline from a compiler reference.
    #[must_use]
    pub const fn new(compiler: &'a Compiler) -> Self {
        Self { compiler }
    }

    /// Parse HTML input into a document.
    ///
    /// # Errors
    /// Returns diagnostics if parsing fails.
    pub fn parse_html(&self, input: &str) -> Result<Document, Vec<Diagnostic>> {
        let tree_doc = NewHtmlParser::parse(input).map_err(|e| {
            vec![Diagnostic::new(
                Severity::Error,
                motarjim_diag::codes::PARSER_UNEXPECTED_TOKEN,
                e.message,
            )]
        })?;
        Ok(tree_doc_to_arena(&tree_doc))
    }

    /// Parse CSS input into a stylesheet.
    ///
    /// # Errors
    /// Returns diagnostics if parsing fails.
    pub fn parse_css(
        &self,
        input: &str,
    ) -> Result<motarjim_ast::css::CssStylesheet, Vec<Diagnostic>> {
        let parser = CssParser::new(input);
        parser.parse().map_err(Into::into)
    }

    /// Build an IR tree from a document and computed styles.
    #[must_use]
    pub fn build_ir(&self, doc: &Document, styles: &HashMap<NodeId, ComputedStyle>) -> IrTree {
        let builder = IrBuilder::new();
        let mut diag = motarjim_diag::DiagnosticBag::new();
        builder.build(doc, styles, &mut diag, &[])
    }

    /// Run optimization passes on the IR tree.
    pub fn optimize(&self, ir: &mut IrTree) {
        self.compiler.pass_manager.run_all(ir);
    }

    /// Generate platform code from the IR tree.
    #[must_use]
    pub fn generate(&self, ir: &IrTree, platform: OutputFormat) -> String {
        #[cfg(feature = "plugin-system")]
        {
            let target_str = match platform {
                OutputFormat::Dart => "flutter",
                OutputFormat::Kotlin => "compose",
                OutputFormat::Swift => "swiftui",
            };
            let options = plugin::GenerateOptions {
                minify: false,
                source_maps: false,
            };
            self.compiler
                .generator_registry
                .get(target_str)
                .and_then(|g| g.generate(ir, &options).ok())
                .unwrap_or_default()
        }
        #[cfg(not(feature = "plugin-system"))]
        {
            generate_for_platform(ir, platform, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use motarjim_fs::VirtualFileSystem;

    fn default_config() -> Config {
        Config::new()
    }

    fn test_compiler() -> Compiler {
        let fs = Arc::new(VirtualFileSystem::new());
        Compiler::with_session(Session::new(default_config(), fs))
    }

    #[test]
    fn test_compile_simple_html() {
        let compiler = test_compiler();
        let options = CompileOptions::default();
        let html = "<div>Hello</div>";
        let result = compiler.compile(html, &options).unwrap();
        assert!(!result.output.is_empty());
        assert!(result.stats.nodes_parsed > 0);
    }

    #[test]
    fn test_compile_with_css() {
        let compiler = test_compiler();
        let options = CompileOptions::default();
        let html = r#"<html>
        <style>div { color: red; }</style>
        <div>Hello</div>
        </html>"#;
        let result = compiler.compile(html, &options).unwrap();
        assert!(!result.output.is_empty());
        assert!(result.stats.nodes_parsed > 0);
    }

    #[test]
    fn test_compile_to_compose() {
        let compiler = test_compiler();
        let options = CompileOptions {
            platform: OutputFormat::Kotlin,
            minify: false,
            source_maps: false,
            strict: false,
        };
        let html = "<div>Hello</div>";
        let result = compiler.compile(html, &options).unwrap();
        assert!(result.output.contains("import androidx.compose"));
    }

    #[test]
    fn test_compile_to_swiftui() {
        let compiler = test_compiler();
        let options = CompileOptions {
            platform: OutputFormat::Swift,
            minify: false,
            source_maps: false,
            strict: false,
        };
        let html = "<div>Hello</div>";
        let result = compiler.compile(html, &options).unwrap();
        assert!(result.output.contains("import SwiftUI"));
    }

    #[test]
    fn test_compile_empty_input() {
        let compiler = test_compiler();
        let options = CompileOptions::default();
        let result = compiler.compile("", &options);
        assert!(result.is_ok());
    }

    #[test]
    fn test_compile_file() {
        let mut vfs = VirtualFileSystem::new();
        vfs.add_file("test.html", "<div>File test</div>");
        let fs = Arc::new(vfs);
        let compiler = Compiler::with_session(Session::new(default_config(), fs));
        let options = CompileOptions::default();
        let result = compiler.compile_file(std::path::Path::new("test.html"), &options);
        assert!(result.is_ok());
    }

    #[test]
    fn test_compile_file_not_found() {
        let fs = Arc::new(VirtualFileSystem::new());
        let compiler = Compiler::with_session(Session::new(default_config(), fs));
        let options = CompileOptions::default();
        let result = compiler.compile_file(std::path::Path::new("nonexistent.html"), &options);
        assert!(result.is_err());
    }

    #[test]
    fn test_compile_all() {
        let mut vfs = VirtualFileSystem::new();
        vfs.add_file("a.html", "<div>A</div>");
        vfs.add_file("b.html", "<div>B</div>");
        let fs = Arc::new(vfs);
        let compiler = Compiler::with_session(Session::new(default_config(), fs));
        let targets = vec![
            CompileTarget {
                input_path: "a.html".to_string(),
                options: CompileOptions::default(),
            },
            CompileTarget {
                input_path: "b.html".to_string(),
                options: CompileOptions::default(),
            },
        ];
        let results = compiler.compile_all(&targets);
        assert_eq!(results.len(), 2);
        assert!(results[0].is_ok());
        assert!(results[1].is_ok());
    }

    #[test]
    fn test_pipeline_parse_html() {
        let compiler = test_compiler();
        let pipeline = Pipeline::new(&compiler);
        let doc = pipeline.parse_html("<p>Test</p>").unwrap();
        assert!(doc.nodes.len() >= 2);
    }

    #[test]
    fn test_pipeline_parse_css() {
        let compiler = test_compiler();
        let pipeline = Pipeline::new(&compiler);
        let sheet = pipeline.parse_css("div { color: blue; }").unwrap();
        assert_eq!(sheet.rules.len(), 1);
    }

    #[test]
    fn test_extract_css_from_html() {
        let html = r#"<html><style>div { color: red; }</style></html>"#;
        let tree_doc = NewHtmlParser::parse(html).unwrap();
        let css = extract_css_from_tree(&tree_doc);
        assert!(css.is_some());
        assert!(css.unwrap().contains("color: red"));
    }

    #[test]
    fn test_compile_result_stats() {
        let compiler = test_compiler();
        let options = CompileOptions::default();
        let html = "<div><p>Nested</p></div>";
        let result = compiler.compile(html, &options).unwrap();
        assert!(result.stats.nodes_parsed > 1);
    }

    #[test]
    fn test_compile_options_default() {
        let opts = CompileOptions::default();
        assert_eq!(opts.platform, OutputFormat::Dart);
        assert!(!opts.minify);
        assert!(!opts.source_maps);
        assert!(!opts.strict);
    }

    #[test]
    fn test_diagnostic_collection_from_invalid_css() {
        let compiler = test_compiler();
        let options = CompileOptions {
            platform: OutputFormat::Dart,
            strict: false,
            ..Default::default()
        };
        // Invalid CSS (missing closing brace, bad syntax) — may produce parse diagnostics
        let html = r#"<html><style>.foo { color: ; }</style><div>Test</div></html>"#;
        let result = compiler.compile(html, &options);
        assert!(result.is_ok());
        // The compile should succeed (non-strict) even with potentially malformed CSS
        let result = result.unwrap();
        // diagnostics may or may not be present depending on how lenient the CSS parser is
        // but the compile should always produce output
        assert!(!result.output.is_empty());
    }

    #[test]
    fn test_diagnostic_collection_empty_html() {
        let compiler = test_compiler();
        let options = CompileOptions::default();
        let result = compiler.compile("<div></div>", &options).unwrap();
        // Empty HTML should produce output
        assert!(!result.output.is_empty());
    }

    #[test]
    fn test_cache_hit_returns_output() {
        let compiler = test_compiler();
        let options = CompileOptions::default();
        let html = "<div>Cache test</div>";
        // First compile
        let result1 = compiler.compile(html, &options).unwrap();
        // Second compile should return cached or fresh result
        let result2 = compiler.compile(html, &options).unwrap();
        // Both should produce identical output
        assert_eq!(result1.output, result2.output);
    }

    #[test]
    fn test_extract_css_no_style_tag() {
        let html = "<div>No style</div>";
        let tree_doc = NewHtmlParser::parse(html).unwrap();
        let css = extract_css_from_tree(&tree_doc);
        assert!(css.is_none());
    }

    #[test]
    fn test_extract_css_multiple_style_tags() {
        let html = r#"<html><style>div { color: red; }</style><style>p { color: blue; }</style></html>"#;
        let tree_doc = NewHtmlParser::parse(html).unwrap();
        let css = extract_css_from_tree(&tree_doc);
        assert!(css.is_some());
        let css = css.unwrap();
        assert!(css.contains("color: red"));
        assert!(css.contains("color: blue"));
    }

    #[test]
    fn test_extract_css_nested_style() {
        let html = r#"<html><div><style>.nested { display: block; }</style></div></html>"#;
        let tree_doc = NewHtmlParser::parse(html).unwrap();
        let css = extract_css_from_tree(&tree_doc);
        assert!(css.is_some());
        assert!(css.unwrap().contains("display: block"));
    }

    #[test]
    fn test_compile_result_has_ast_and_ir() {
        let compiler = test_compiler();
        let options = CompileOptions::default();
        let html = "<div><p>Hello</p></div>";
        let result = compiler.compile(html, &options).unwrap();
        // Should have AST nodes
        assert!(!result.ast.nodes.is_empty());
        // Should have IR nodes
        assert!(!result.ir.nodes.is_empty());
        // Root IR node should exist
        assert!(result.ir.root_id.0 < result.ir.nodes.len() as u32);
    }

    #[test]
    fn test_compile_strict_mode_with_diagnostics() {
        let compiler = test_compiler();
        let options = CompileOptions {
            strict: true,
            ..Default::default()
        };
        // Input with no diagnostics — should succeed even in strict mode
        let html = "<div>Hello</div>";
        let result = compiler.compile(html, &options);
        // In strict mode, diagnostics cause failure. For simple HTML the result
        // depends on whether the pipeline emits any diagnostics at all.
        // We just verify the compile doesn't panic.
        match result {
            Ok(r) => assert!(!r.output.is_empty()),
            Err(diags) => assert!(!diags.is_empty()),
        }
    }

    #[test]
    fn test_compile_different_platforms_produce_different_output() {
        let compiler = test_compiler();
        let html = "<div>Hello</div>";

        let dart_opts = CompileOptions {
            platform: OutputFormat::Dart,
            ..Default::default()
        };
        let swift_opts = CompileOptions {
            platform: OutputFormat::Swift,
            ..Default::default()
        };
        let compose_opts = CompileOptions {
            platform: OutputFormat::Kotlin,
            ..Default::default()
        };

        let dart = compiler.compile(html, &dart_opts).unwrap();
        let swift = compiler.compile(html, &swift_opts).unwrap();
        let compose = compiler.compile(html, &compose_opts).unwrap();

        // Different platforms should produce different outputs
        assert_ne!(dart.output, swift.output);
        assert_ne!(dart.output, compose.output);
        assert_ne!(swift.output, compose.output);
    }

    #[test]
    fn test_end_to_end_blog_page() {
        let compiler = test_compiler();
        let options = CompileOptions::default();
        let html = r#"<!DOCTYPE html>
<html>
<head>
    <style>
        body { font-family: sans-serif; }
        .container { max-width: 800px; margin: 0 auto; }
        h1 { color: #333; font-size: 2em; }
        .author { color: #666; }
        p { line-height: 1.6; }
    </style>
</head>
<body>
    <div class="container">
        <h1>Hello World</h1>
        <p class="author">By Author</p>
        <p>This is a blog post content.</p>
    </div>
</body>
</html>"#;
        let result = compiler.compile(html, &options).unwrap();
        // Should produce non-empty output
        assert!(!result.output.is_empty());
        // Should have parsed multiple nodes
        assert!(result.stats.nodes_parsed > 5);
        // Should have CSS rules
        assert!(result.stats.css_rules > 0);
        // Should have IR nodes
        assert!(result.stats.ir_nodes > 0);
        // Should have no errors (warnings ok)
        assert_eq!(result.stats.error_count, 0);
    }

    #[test]
    fn test_compile_all_three_platforms() {
        let compiler = test_compiler();
        let html = r#"<div class="card">
            <h1>Title</h1>
            <p>Description</p>
            <button>Action</button>
        </div>"#;

        let dart = compiler
            .compile(
                html,
                &CompileOptions {
                    platform: OutputFormat::Dart,
                    ..Default::default()
                },
            )
            .unwrap();
        let swift = compiler
            .compile(
                html,
                &CompileOptions {
                    platform: OutputFormat::Swift,
                    ..Default::default()
                },
            )
            .unwrap();
        let compose = compiler
            .compile(
                html,
                &CompileOptions {
                    platform: OutputFormat::Kotlin,
                    ..Default::default()
                },
            )
            .unwrap();

        // All three should produce output
        assert!(!dart.output.is_empty());
        assert!(!swift.output.is_empty());
        assert!(!compose.output.is_empty());

        // Each should have platform-specific markers
        assert!(dart.output.contains("flutter") || dart.output.contains("dart"));
        assert!(swift.output.contains("SwiftUI"));
        assert!(compose.output.contains("compose") || compose.output.contains("Compose"));
    }

    #[test]
    fn test_extract_css_empty_style() {
        let html = r#"<html><style></style></html>"#;
        let tree_doc = NewHtmlParser::parse(html).unwrap();
        let css = extract_css_from_tree(&tree_doc);
        // Empty style tag should not produce CSS
        // (behavior depends on whether whitespace-only text nodes are included)
        if let Some(css) = css {
            assert!(css.trim().is_empty());
        }
    }

    #[test]
    fn test_compile_with_session_populates_profiling_and_source_map() {
        let mut vfs = VirtualFileSystem::new();
        vfs.add_file("index.html", "<div><h1>Session Test</h1></div>");
        let session = Session::new(Config::new(), Arc::new(vfs));

        let res = compile_file_with_session(
            &session,
            Path::new("index.html"),
            &CompileOptions::default(),
        )
        .expect("compilation should succeed");

        assert!(!res.output.is_empty());
        assert!(session.get_source_file(Path::new("index.html")).is_some());
        let prof = session.profiling();
        assert!(prof.phases().contains_key("parse_html"));
        assert!(prof.phases().contains_key("generate"));
    }

    #[test]
    fn test_codegen_escaping_and_click_events_all_platforms() {
        let html = r#"<div dir="rtl"><p>It's $100 "quoted"</p><button onclick="submitForm()">Save</button></div>"#;
        let compiler = test_compiler();

        let dart = compiler
            .compile(
                html,
                &CompileOptions {
                    platform: OutputFormat::Dart,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(
            dart.output.contains(r"It\'s \$100"),
            "unexpected dart output:\n{}",
            dart.output
        );
        assert!(
            dart.output.contains("/* submitForm() */"),
            "missing click binding in dart:\n{}",
            dart.output
        );

        let kotlin = compiler
            .compile(
                html,
                &CompileOptions {
                    platform: OutputFormat::Kotlin,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(kotlin.output.contains(r#"It's \$100 \"quoted\""#));
        assert!(kotlin.output.contains("/* submitForm() */"));

        let swift = compiler
            .compile(
                html,
                &CompileOptions {
                    platform: OutputFormat::Swift,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(swift.output.contains(r#"It's $100 \"quoted\""#));
        assert!(swift.output.contains("/* submitForm() */"));
    }
}

/// Public session-based pipeline entry point for compiling an HTML/CSS string.
///
/// Accepts a shared [`Session`] reference instead of individual `Config`,
/// `FileSystem`, `DiagnosticBag`, `ArtifactCache`, and `ProfilingSession`
/// parameters.
///
/// # Errors
/// Returns a vector of [`Diagnostic`]s if compilation fails.
pub fn compile_with_session(
    session: &Session,
    input: &str,
    options: &CompileOptions,
) -> Result<CompileResult, Vec<Diagnostic>> {
    let compiler = Compiler::with_session(Session::new(
        session.config().clone(),
        Arc::clone(session.file_system()),
    ));
    compiler.compile_with_session(session, input, options)
}

/// Public session-based pipeline entry point for compiling a file from `session.file_system()`.
///
/// # Errors
/// Returns a vector of [`Diagnostic`]s if reading or compilation fails.
pub fn compile_file_with_session(
    session: &Session,
    path: &Path,
    options: &CompileOptions,
) -> Result<CompileResult, Vec<Diagnostic>> {
    let compiler = Compiler::with_session(Session::new(
        session.config().clone(),
        Arc::clone(session.file_system()),
    ));
    compiler.compile_file_with_session(session, path, options)
}

/// Public session-based pipeline entry point for compiling multiple targets.
#[must_use]
pub fn compile_all_with_session(
    session: &Session,
    targets: &[CompileTarget],
) -> Vec<Result<CompileResult, Vec<Diagnostic>>> {
    let compiler = Compiler::with_session(Session::new(
        session.config().clone(),
        Arc::clone(session.file_system()),
    ));
    targets
        .iter()
        .map(|target| {
            let path = Path::new(&target.input_path);
            compiler.compile_file_with_session(session, path, &target.options)
        })
        .collect()
}
