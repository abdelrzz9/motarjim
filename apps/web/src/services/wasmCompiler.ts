import type { CompileRequest, CompileResult, Diagnostic, PipelineStage, Severity } from './types';
import { compile as pipelineCompile, cancelCurrentCompilation } from './compilerPipeline';
import { logger } from './logger';

interface WasmCompilerInstance {
  compile: (
    html: string,
    css: string | null,
    js: string | null,
    platform: string,
  ) => string;
  compile_with_options?: (
    html: string,
    css: string | null,
    js: string | null,
    platform: string,
    minify: boolean,
    strict: boolean,
  ) => string;
}

interface RawWasmDiagnostic {
  severity?: string;
  code?: string;
  title?: string;
  explanation?: string;
  suggestions?: string[];
  notes?: string[];
}

interface RawWasmResponse {
  success?: boolean;
  code?: string;
  diagnostics?: RawWasmDiagnostic[];
  errors?: string[];
  stats?: {
    nodes?: number;
    css_rules?: number;
    ir_nodes?: number;
    optimizations_applied?: number;
    nodes_removed?: number;
    time_ms?: number;
  };
}

let wasmModule: WasmCompilerInstance | null = null;
let wasmAvailable: boolean | null = null;

function loadScript(url: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const existing = document.querySelector(`script[src="${url}"]`);
    if (existing) {
      resolve();
      return;
    }
    const script = document.createElement('script');
    script.src = url;
    script.type = 'module';
    script.onload = () => resolve();
    script.onerror = () => reject(new Error(`Failed to load ${url}`));
    document.head.appendChild(script);
  });
}

async function loadWasm(): Promise<WasmCompilerInstance | null> {
  if (wasmModule) return wasmModule;
  if (wasmAvailable === false) return null;
  try {
    await loadScript('/wasm/motarjim_wasm.js');
    if (window.motarjim_wasm_init) await window.motarjim_wasm_init();
    const WasmCtor = window.WasmCompiler;
    if (!WasmCtor) throw new Error('WasmCompiler not found');
    wasmModule = new WasmCtor() as unknown as WasmCompilerInstance;
    wasmAvailable = true;
    logger.info('WasmCompiler', 'WASM v2 Session compiler loaded successfully');
    return wasmModule;
  } catch {
    logger.warn('WasmCompiler', 'WASM not available, using TypeScript pipeline');
    wasmAvailable = false;
    return null;
  }
}

function normalizeSeverity(sev?: string): Severity {
  switch (sev) {
    case 'error':
    case 'warning':
    case 'info':
    case 'hint':
    case 'note':
      return sev;
    default:
      return 'warning';
  }
}

function parseWasmDiagnostics(raw: RawWasmResponse): Diagnostic[] {
  if (Array.isArray(raw.diagnostics)) {
    return raw.diagnostics.map((d) => ({
      severity: normalizeSeverity(d.severity),
      code: String(d.code ?? 'M0000'),
      title: String(d.title ?? 'Compiler Diagnostic'),
      explanation: String(d.explanation ?? ''),
      suggestions: Array.isArray(d.suggestions) ? d.suggestions.map(String) : [],
      notes: Array.isArray(d.notes) ? d.notes.map(String) : [],
    }));
  }
  if (Array.isArray(raw.errors)) {
    return raw.errors.map((err) => ({
      severity: 'error' as const,
      code: 'M0001',
      title: 'Compilation Error',
      explanation: String(err),
      suggestions: [],
      notes: [],
    }));
  }
  return [];
}

export async function compile(
  request: CompileRequest,
  onStage?: (stage: PipelineStage) => void,
): Promise<CompileResult> {
  const compiler = await loadWasm();
  if (compiler) {
    try {
      onStage?.('parsing_html');
      const css = request.css?.trim() ? request.css : null;
      const js = request.js?.trim() ? request.js : null;
      const minify = Boolean(request.minify);

      onStage?.('building_ir');
      const resultJson = compiler.compile_with_options
        ? compiler.compile_with_options(request.html, css, js, request.platform, minify, false)
        : compiler.compile(request.html, css, js, request.platform);

      const raw = JSON.parse(resultJson) as RawWasmResponse;
      if (raw && typeof raw === 'object' && typeof raw.code === 'string') {
        const diagnostics = parseWasmDiagnostics(raw);
        const success = raw.success ?? !diagnostics.some((d) => d.severity === 'error');
        const stats = raw.stats;
        const jsLines = js ? (js.match(/\n/g) || []).length + 1 : 0;

        const result: CompileResult = {
          success,
          code: raw.code,
          diagnostics,
          stats: {
            nodesParsed: Number(stats?.nodes ?? 0),
            cssRules: Number(stats?.css_rules ?? 0),
            irNodes: Number(stats?.ir_nodes ?? 0),
            jsNodes: jsLines,
            timeMs: Number(stats?.time_ms ?? 0),
            parseTimeMs: 0,
            genTimeMs: 0,
          },
        };
        onStage?.(success ? 'complete' : 'failed');
        logger.info('WasmCompiler', 'WASM v2 compilation finished', {
          success,
          diagnostics: diagnostics.length,
          irNodes: result.stats.irNodes,
        });
        return result;
      }
      throw new Error('Invalid WASM response payload');
    } catch (err) {
      logger.warn('WasmCompiler', 'WASM compile failed, falling back to TS pipeline', {
        error: String(err),
      });
      wasmAvailable = false;
      wasmModule = null;
    }
  }

  return pipelineCompile(request, onStage);
}

export function cancelCompilation(): void {
  cancelCurrentCompilation();
}
