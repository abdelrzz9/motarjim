import * as vscode from 'vscode';
import * as cp from 'child_process';
import * as fs from 'fs';
import * as path from 'path';
import { selectPlatform, getCompilerConfig } from './commands';

let outputChannel: vscode.OutputChannel;
let diagnosticCollection: vscode.DiagnosticCollection;
let statusBarItem: vscode.StatusBarItem;

function runMotarjimCli(args: string[], cwd?: string): Promise<{ stdout: string; stderr: string; exitCode: number }> {
  return new Promise((resolve) => {
    cp.execFile('motarjim', args, { cwd, maxBuffer: 10 * 1024 * 1024 }, (error, stdout, stderr) => {
      const exitCode = error && typeof error.code === 'number' ? error.code : error ? 1 : 0;
      resolve({ stdout: stdout ?? '', stderr: stderr ?? '', exitCode });
    });
  });
}

function parseCliDiagnostics(stderr: string): vscode.Diagnostic[] {
  const diagnostics: vscode.Diagnostic[] = [];
  for (const rawLine of stderr.split('\n')) {
    const line = rawLine.trim();
    if (!line) continue;
    const severity = line.toLowerCase().includes('error')
      ? vscode.DiagnosticSeverity.Error
      : line.toLowerCase().includes('warn')
        ? vscode.DiagnosticSeverity.Warning
        : vscode.DiagnosticSeverity.Information;
    diagnostics.push(
      new vscode.Diagnostic(
        new vscode.Range(0, 0, 0, 1),
        line,
        severity
      )
    );
  }
  return diagnostics;
}

export function activate(context: vscode.ExtensionContext) {
  outputChannel = vscode.window.createOutputChannel('Motarjim');
  diagnosticCollection = vscode.languages.createDiagnosticCollection('motarjim');
  outputChannel.appendLine('Motarjim v2 extension activated');

  statusBarItem = vscode.window.createStatusBarItem(
    vscode.StatusBarAlignment.Right,
    100
  );
  statusBarItem.text = '$(symbol-event) Motarjim';
  statusBarItem.tooltip = 'Motarjim v2 Compiler';
  statusBarItem.command = 'motarjim.compileFile';
  statusBarItem.show();

  context.subscriptions.push(
    vscode.commands.registerCommand('motarjim.openPlayground', () => {
      vscode.env.openExternal(vscode.Uri.parse('http://localhost:3000'));
    })
  );

  context.subscriptions.push(
    vscode.commands.registerCommand('motarjim.compileFile', async () => {
      const editor = vscode.window.activeTextEditor;
      if (!editor) {
        vscode.window.showWarningMessage('No active editor');
        return;
      }
      const document = editor.document;
      if (document.languageId !== 'html') {
        vscode.window.showWarningMessage('Active file is not an HTML document');
        return;
      }

      if (document.isDirty) {
        await document.save();
      }

      const platform = await selectPlatform();
      if (!platform) return;

      const config = await getCompilerConfig();
      const args = ['compile', document.fileName, '--platform', platform];
      if (config.minify) {
        args.push('--minify');
      }

      outputChannel.appendLine(`[v2] Compiling: ${document.fileName}`);
      outputChannel.appendLine(`[v2] Command: motarjim ${args.join(' ')}`);

      await vscode.window.withProgress(
        {
          location: vscode.ProgressLocation.Notification,
          title: `Motarjim: Compiling to ${platform}...`,
          cancellable: false,
        },
        async () => {
          const workspaceDir = vscode.workspace.getWorkspaceFolder(document.uri)?.uri.fsPath;
          const result = await runMotarjimCli(args, workspaceDir);

          diagnosticCollection.delete(document.uri);
          if (result.stderr.trim()) {
            outputChannel.appendLine(result.stderr);
            diagnosticCollection.set(document.uri, parseCliDiagnostics(result.stderr));
          }

          if (result.exitCode === 0) {
            if (result.stdout.trim()) {
              outputChannel.appendLine(result.stdout);
            }
            vscode.window.showInformationMessage(
              `Motarjim compiled ${path.basename(document.fileName)} to ${platform}.`
            );
          } else {
            vscode.window.showErrorMessage(
              `Motarjim compilation failed (exit ${result.exitCode}). Check the Motarjim output panel.`
            );
            outputChannel.show(true);
          }
        }
      );
    })
  );

  context.subscriptions.push(
    vscode.commands.registerCommand('motarjim.showOutput', () => {
      outputChannel.show();
    })
  );

  context.subscriptions.push(
    vscode.commands.registerCommand('motarjim.clearCache', () => {
      const folders = vscode.workspace.workspaceFolders ?? [];
      let cleared = 0;
      for (const folder of folders) {
        const cacheDir = path.join(folder.uri.fsPath, '.motarjim', 'cache');
        if (fs.existsSync(cacheDir)) {
          fs.rmSync(cacheDir, { recursive: true, force: true });
          cleared += 1;
        }
      }
      outputChannel.appendLine(`Cleared Motarjim cache (${cleared} workspace folder(s))`);
      vscode.window.showInformationMessage('Motarjim cache cleared');
    })
  );

  context.subscriptions.push(outputChannel, diagnosticCollection, statusBarItem);
}

export function deactivate() {
  outputChannel?.dispose();
  diagnosticCollection?.dispose();
  statusBarItem?.dispose();
}
