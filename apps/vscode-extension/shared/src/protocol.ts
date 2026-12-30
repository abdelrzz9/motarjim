export enum MotarjimPlatform {
  Flutter = 'flutter',
  Compose = 'compose',
  SwiftUI = 'swiftui',
}

export enum DiagnosticCode {
  InvalidSyntax = 1001,
  UnknownElement = 1002,
  UnknownAttribute = 1003,
  InvalidAttributeValue = 1004,
  MissingRequiredAttribute = 1005,
  DeprecatedElement = 1006,
  TypeMismatch = 1007,
}

export interface MotarjimConfiguration {
  defaultPlatform: MotarjimPlatform;
  minifyOutput: boolean;
  enableDiagnostics: boolean;
  formatOnSave: boolean;
}

export interface CompileRequest {
  uri: string;
  text: string;
  css?: string;
  js?: string;
  platform: MotarjimPlatform;
  minify: boolean;
  strict?: boolean;
}

export interface CompileStats {
  nodesParsed: number;
  cssRules: number;
  irNodes: number;
  timeMs: number;
}

export interface CompileResponse {
  success: boolean;
  output?: string;
  diagnostics?: DiagnosticItem[];
  stats?: CompileStats;
  error?: string;
}

export interface FormatRequest {
  uri: string;
  text: string;
}

export interface FormatResponse {
  success: boolean;
  formattedText?: string;
  error?: string;
}

export interface DiagnosticRequest {
  uri: string;
  text: string;
}

export interface DiagnosticItem {
  code: DiagnosticCode;
  severity?: 'error' | 'warning' | 'info' | 'hint';
  message: string;
  line: number;
  column: number;
  length: number;
  suggestions?: string[];
}

export interface DiagnosticResponse {
  diagnostics: DiagnosticItem[];
}

export const LSP_METHODS = {
  COMPILE: 'motarjim/compile',
  FORMAT: 'motarjim/format',
  DIAGNOSE: 'motarjim/diagnose',
  GET_CONFIG: 'motarjim/getConfig',
  SET_CONFIG: 'motarjim/setConfig',
  GET_PLATFORMS: 'motarjim/getPlatforms',
} as const;
