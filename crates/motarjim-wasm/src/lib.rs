//! WASM bindings for the Motarjim compiler.
//!
//! Provides JavaScript bindings for the v2 Session/Driver compiler pipeline
//! via `wasm-bindgen`, enabling the compiler to run in web browsers with
//! identical behavior to the CLI.

#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![warn(clippy::all)]
#![allow(clippy::pedantic, clippy::nursery)]

use motarjim_driver::{compile_with_session, CompileOptions, Session};
use wasm_bindgen::prelude::*;

/// Structured diagnostic serialized for JavaScript/Web Playground consumers.
#[derive(serde::Serialize)]
struct WasmDiagnostic {
    severity: &'static str,
    code: String,
    title: String,
    explanation: String,
    suggestions: Vec<String>,
    notes: Vec<String>,
}

/// Structured compilation statistics serialized for JavaScript consumers.
#[derive(serde::Serialize)]
struct WasmStats {
    nodes: usize,
    css_rules: usize,
    ir_nodes: usize,
    optimizations_applied: usize,
    nodes_removed: usize,
    time_ms: u64,
}

/// Structured compilation response serialized to JSON for JavaScript consumers.
#[derive(serde::Serialize)]
struct WasmCompileResponse {
    success: bool,
    code: String,
    diagnostics: Vec<WasmDiagnostic>,
    stats: WasmStats,
}

fn map_diagnostic(d: &motarjim_diag::Diagnostic) -> WasmDiagnostic {
    let severity = match d.severity {
        motarjim_diag::Severity::Error => "error",
        motarjim_diag::Severity::Warning => "warning",
        motarjim_diag::Severity::Info => "info",
        motarjim_diag::Severity::Hint => "hint",
        motarjim_diag::Severity::Note => "note",
    };
    WasmDiagnostic {
        severity,
        code: format!("M{:04}", d.code.number),
        title: d.code.message.to_string(),
        explanation: d.message.clone(),
        suggestions: d.suggestions.clone(),
        notes: d.notes.clone(),
    }
}

fn parse_platform(platform: &str) -> motarjim_config::OutputFormat {
    match platform.to_ascii_lowercase().as_str() {
        "compose" | "kotlin" => motarjim_config::OutputFormat::Kotlin,
        "swiftui" | "swift" => motarjim_config::OutputFormat::Swift,
        _ => motarjim_config::OutputFormat::Dart,
    }
}

fn combine_inputs(html: &str, css: Option<&str>, js: Option<&str>) -> String {
    let mut combined = String::with_capacity(
        html.len() + css.map_or(0, |s| s.len() + 18) + js.map_or(0, |s| s.len() + 20),
    );
    if let Some(css_text) = css {
        if !css_text.trim().is_empty() {
            combined.push_str("<style>");
            combined.push_str(css_text);
            combined.push_str("</style>\n");
        }
    }
    combined.push_str(html);
    if let Some(js_text) = js {
        if !js_text.trim().is_empty() {
            combined.push_str("\n<script>");
            combined.push_str(js_text);
            combined.push_str("</script>");
        }
    }
    combined
}

/// WASM wrapper for the Motarjim v2 Session-based compiler pipeline.
#[wasm_bindgen]
pub struct WasmCompiler {
    /// Shared compiler session owning config, VFS, diagnostics, and profiling.
    session: Session,
}

impl Default for WasmCompiler {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl WasmCompiler {
    /// Create a new compiler instance backed by a v2 [`Session`].
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        let config = motarjim_config::Config::new();
        let fs = std::sync::Arc::new(motarjim_fs::VirtualFileSystem::new());
        let session = Session::new(config, fs);
        Self { session }
    }

    /// Compile HTML, optional CSS, and optional JavaScript to the target platform.
    ///
    /// Returns a JSON string matching `WasmCompileResponse`.
    #[wasm_bindgen]
    pub fn compile(
        &self,
        html: &str,
        css: Option<String>,
        js: Option<String>,
        platform: &str,
    ) -> String {
        self.compile_with_options(html, css, js, platform, false, false)
    }

    /// Compile HTML/CSS/JS with explicit `minify` and `strict` flags.
    #[wasm_bindgen]
    pub fn compile_with_options(
        &self,
        html: &str,
        css: Option<String>,
        js: Option<String>,
        platform: &str,
        minify: bool,
        strict: bool,
    ) -> String {
        let options = CompileOptions {
            platform: parse_platform(platform),
            minify,
            source_maps: false,
            strict,
        };

        let input = combine_inputs(html, css.as_deref(), js.as_deref());

        let response = match compile_with_session(&self.session, &input, &options) {
            Ok(result) => WasmCompileResponse {
                success: result.stats.error_count == 0,
                code: result.output,
                diagnostics: result.diagnostics.iter().map(map_diagnostic).collect(),
                stats: WasmStats {
                    nodes: result.stats.nodes_parsed,
                    css_rules: result.stats.css_rules,
                    ir_nodes: result.stats.ir_nodes,
                    optimizations_applied: result.stats.optimizations_applied,
                    nodes_removed: result.stats.nodes_removed,
                    time_ms: result.stats.time_ms,
                },
            },
            Err(diagnostics) => WasmCompileResponse {
                success: false,
                code: String::new(),
                diagnostics: diagnostics.iter().map(map_diagnostic).collect(),
                stats: WasmStats {
                    nodes: 0,
                    css_rules: 0,
                    ir_nodes: 0,
                    optimizations_applied: 0,
                    nodes_removed: 0,
                    time_ms: 0,
                },
            },
        };

        serde_json::to_string(&response).unwrap_or_else(|e| {
            format!("{{\"success\":false,\"code\":\"\",\"diagnostics\":[{{\"severity\":\"error\",\"code\":\"M0001\",\"title\":\"Serialization Error\",\"explanation\":\"{e}\",\"suggestions\":[],\"notes\":[]}}],\"stats\":{{\"nodes\":0,\"css_rules\":0,\"ir_nodes\":0,\"optimizations_applied\":0,\"nodes_removed\":0,\"time_ms\":0}}}}")
        })
    }

    /// Get compiler crate version info.
    #[wasm_bindgen]
    #[must_use]
    pub fn version() -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_compiler_compiles_html_css_js_all_platforms() {
        let compiler = WasmCompiler::new();
        for platform in ["flutter", "compose", "swiftui"] {
            let json = compiler.compile(
                "<div class=\"card\"><h1>Hello</h1><button>Click</button></div>",
                Some(".card { display: flex; flex-direction: column; }".to_string()),
                Some("function onClick() { console.log('hi'); }".to_string()),
                platform,
            );
            let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
            assert_eq!(parsed["success"], true, "failed for platform {platform}");
            assert!(!parsed["code"].as_str().unwrap_or_default().is_empty());
            assert!(parsed["stats"]["ir_nodes"].as_u64().unwrap_or(0) > 0);
        }
    }
}
