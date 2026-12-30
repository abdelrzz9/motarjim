# Dependency Graph

```mermaid
graph TD
    motarjim_ast[[motarjim-ast]]
    motarjim_ast_css[[motarjim-ast-css]]
    motarjim_ast_html[[motarjim-ast-html]]
    motarjim_ast_ir[[motarjim-ast-ir]]
    motarjim_cache[[motarjim-cache]]
    motarjim_cli[[motarjim-cli]]
    motarjim_config[[motarjim-config]]
    motarjim_driver[[motarjim-driver]]
    motarjim_css[[motarjim-css]]
    motarjim_diag[[motarjim-diag]]
    motarjim_errors[[motarjim-errors]]
    motarjim_ffi[[motarjim-ffi]]
    motarjim_formatter[[motarjim-formatter]]
    motarjim_fs[[motarjim-fs]]
    motarjim_gen_compose[[motarjim-gen-compose]]
    motarjim_gen_flutter[[motarjim-gen-flutter]]
    motarjim_gen_swiftui[[motarjim-gen-swiftui]]
    motarjim_html[[motarjim-html]]
    motarjim_incremental[[motarjim-incremental]]
    motarjim_ir[[motarjim-ir]]
    motarjim_js[[motarjim-js]]
    motarjim_lexer[[motarjim-lexer]]
    motarjim_lsp[[motarjim-lsp]]
    motarjim_optimizer[[motarjim-optimizer]]
    motarjim_parser[[motarjim-parser]]
    motarjim_profiling[[motarjim-profiling]]
    motarjim_selectors[[motarjim-selectors]]
    motarjim_serialize[[motarjim-serialize]]
    motarjim_session[[motarjim-session]]
    motarjim_span[[motarjim-span]]
    motarjim_test_utils[[motarjim-test-utils]]
    motarjim_wasm[[motarjim-wasm]]

    motarjim_ast --> motarjim_ast_css
    motarjim_ast --> motarjim_ast_html
    motarjim_ast --> motarjim_ast_ir
    motarjim_ast --> motarjim_span
    motarjim_ast_css --> motarjim_ast_html
    motarjim_ast_css --> motarjim_span
    motarjim_ast_ir --> motarjim_ast_css
    motarjim_ast_ir --> motarjim_ast_html
    motarjim_cache --> motarjim_diag
    motarjim_cache --> motarjim_fs
    motarjim_cache --> motarjim_serialize
    motarjim_cache --> motarjim_span
    motarjim_cli --> motarjim_config
    motarjim_cli --> motarjim_driver
    motarjim_cli --> motarjim_diag
    motarjim_cli --> motarjim_fs
    motarjim_cli --> motarjim_js
    motarjim_cli --> motarjim_profiling
    motarjim_cli --> motarjim_span
    motarjim_config --> motarjim_diag
    motarjim_config --> motarjim_fs
    motarjim_config --> motarjim_span
    motarjim_driver --> motarjim_ast
    motarjim_driver --> motarjim_ast_html
    motarjim_driver --> motarjim_cache
    motarjim_driver --> motarjim_config
    motarjim_driver --> motarjim_css
    motarjim_driver --> motarjim_diag
    motarjim_driver --> motarjim_formatter
    motarjim_driver --> motarjim_fs
    motarjim_driver --> motarjim_gen_compose
    motarjim_driver --> motarjim_gen_flutter
    motarjim_driver --> motarjim_gen_swiftui
    motarjim_driver --> motarjim_html
    motarjim_driver --> motarjim_incremental
    motarjim_driver --> motarjim_ir
    motarjim_driver --> motarjim_lexer
    motarjim_driver --> motarjim_optimizer
    motarjim_driver --> motarjim_parser
    motarjim_driver --> motarjim_profiling
    motarjim_driver --> motarjim_selectors
    motarjim_driver --> motarjim_session
    motarjim_driver --> motarjim_span
    motarjim_css --> motarjim_ast
    motarjim_css --> motarjim_ast_css
    motarjim_css --> motarjim_ast_html
    motarjim_css --> motarjim_diag
    motarjim_css --> motarjim_lexer
    motarjim_css --> motarjim_selectors
    motarjim_css --> motarjim_span
    motarjim_diag --> motarjim_errors
    motarjim_diag --> motarjim_span
    motarjim_errors --> motarjim_span
    motarjim_ffi --> motarjim_config
    motarjim_ffi --> motarjim_driver
    motarjim_ffi --> motarjim_fs
    motarjim_formatter --> motarjim_ast
    motarjim_formatter --> motarjim_diag
    motarjim_formatter --> motarjim_span
    motarjim_fs --> motarjim_diag
    motarjim_fs --> motarjim_span
    motarjim_gen_compose --> motarjim_ast
    motarjim_gen_compose --> motarjim_ast_html
    motarjim_gen_compose --> motarjim_diag
    motarjim_gen_compose --> motarjim_formatter
    motarjim_gen_compose --> motarjim_ir
    motarjim_gen_compose --> motarjim_span
    motarjim_gen_flutter --> motarjim_ast
    motarjim_gen_flutter --> motarjim_ast_html
    motarjim_gen_flutter --> motarjim_diag
    motarjim_gen_flutter --> motarjim_formatter
    motarjim_gen_flutter --> motarjim_ir
    motarjim_gen_flutter --> motarjim_span
    motarjim_gen_swiftui --> motarjim_ast
    motarjim_gen_swiftui --> motarjim_ast_html
    motarjim_gen_swiftui --> motarjim_diag
    motarjim_gen_swiftui --> motarjim_formatter
    motarjim_gen_swiftui --> motarjim_ir
    motarjim_gen_swiftui --> motarjim_span
    motarjim_incremental --> motarjim_cache
    motarjim_incremental --> motarjim_diag
    motarjim_incremental --> motarjim_fs
    motarjim_incremental --> motarjim_span
    motarjim_ir --> motarjim_ast
    motarjim_ir --> motarjim_ast_html
    motarjim_ir --> motarjim_ast_ir
    motarjim_ir --> motarjim_diag
    motarjim_ir --> motarjim_selectors
    motarjim_ir --> motarjim_span
    motarjim_js --> motarjim_diag
    motarjim_js --> motarjim_lexer
    motarjim_js --> motarjim_span
    motarjim_lexer --> motarjim_ast
    motarjim_lexer --> motarjim_diag
    motarjim_lexer --> motarjim_span
    motarjim_lsp --> motarjim_ast
    motarjim_lsp --> motarjim_cache
    motarjim_lsp --> motarjim_config
    motarjim_lsp --> motarjim_driver
    motarjim_lsp --> motarjim_diag
    motarjim_lsp --> motarjim_fs
    motarjim_lsp --> motarjim_parser
    motarjim_lsp --> motarjim_span
    motarjim_optimizer --> motarjim_ast
    motarjim_optimizer --> motarjim_ast_html
    motarjim_optimizer --> motarjim_diag
    motarjim_optimizer --> motarjim_span
    motarjim_parser --> motarjim_ast
    motarjim_parser --> motarjim_ast_css
    motarjim_parser --> motarjim_diag
    motarjim_parser --> motarjim_lexer
    motarjim_parser --> motarjim_span
    motarjim_selectors --> motarjim_ast
    motarjim_selectors --> motarjim_diag
    motarjim_selectors --> motarjim_span
    motarjim_serialize --> motarjim_ast
    motarjim_serialize --> motarjim_ast_html
    motarjim_session --> motarjim_cache
    motarjim_session --> motarjim_config
    motarjim_session --> motarjim_diag
    motarjim_session --> motarjim_fs
    motarjim_session --> motarjim_incremental
    motarjim_session --> motarjim_profiling
    motarjim_session --> motarjim_span
    motarjim_test_utils --> motarjim_config
    motarjim_test_utils --> motarjim_driver
    motarjim_test_utils --> motarjim_diag
    motarjim_test_utils --> motarjim_fs
    motarjim_test_utils --> motarjim_span
    motarjim_wasm --> motarjim_config
    motarjim_wasm --> motarjim_driver
    motarjim_wasm --> motarjim_diag
    motarjim_wasm --> motarjim_fs
    motarjim_wasm --> motarjim_span
```
