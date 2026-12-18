// jwrap for VS Code: wraps Japanese plain text to a fixed display width.
//
// All formatting is done by jwrap-wasm (the jwrap library compiled to WebAssembly).
// This file holds what is specific to VS Code: commands, settings and diagnostics.
// Positions from jwrap-wasm are 0-based lines and UTF-16 columns, as in the VS Code API.

import * as os from "node:os";
import * as path from "node:path";
import * as vscode from "vscode";
import { Formatter } from "../wasm/jwrap_wasm";

/** Replace lines start..end (end exclusive) with lines. */
interface LineEdit {
  start: number;
  end: number;
  lines: string[];
}

interface Problem {
  line: number;
  col: number;
  endCol: number;
  code: string;
  message: string;
}

let diagnostics: vscode.DiagnosticCollection;

export function activate(context: vscode.ExtensionContext): void {
  diagnostics = vscode.languages.createDiagnosticCollection("jwrap");
  context.subscriptions.push(
    diagnostics,
    vscode.commands.registerTextEditorCommand("jwrap.format", (editor) => run(() => format(editor))),
    vscode.commands.registerTextEditorCommand("jwrap.lint", (editor) => run(() => lintDocument(editor.document))),
    // diagnostics are not moved with edits, so drop them once the text changes
    vscode.workspace.onDidChangeTextDocument((e) => {
      if (e.contentChanges.length > 0) {
        diagnostics.delete(e.document.uri);
      }
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => diagnostics.delete(doc.uri)),
  );
}

export function deactivate(): void {}

async function run(f: () => Promise<void>): Promise<void> {
  try {
    await f();
  } catch (e) {
    vscode.window.showErrorMessage(`jwrap: ${e instanceof Error ? e.message : String(e)}`);
  }
}

// ---------------------------------------------------------------------------
// Settings

/** Creates a Formatter from the settings that apply to the document. Free it after use. */
async function createFormatter(doc: vscode.TextDocument): Promise<Formatter> {
  const cfg = vscode.workspace.getConfiguration("jwrap", doc);
  const options: Record<string, unknown> = {
    width: cfg.get<number>("width"),
    hang: cfg.get<string>("hang"),
    ambiwidth: cfg.get<number>("ambiwidth"),
  };
  const file = cfg.get<string>("configFile");
  if (file) {
    options.config = await readConfigFile(file, doc);
  }
  return new Formatter(options);
}

async function readConfigFile(file: string, doc: vscode.TextDocument): Promise<string> {
  let p = file.startsWith("~") ? path.join(os.homedir(), file.slice(1)) : file;
  if (!path.isAbsolute(p)) {
    const folder = vscode.workspace.getWorkspaceFolder(doc.uri) ?? vscode.workspace.workspaceFolders?.[0];
    if (!folder) {
      throw new Error(`cannot resolve the relative config file path ${file} without a workspace folder`);
    }
    p = path.join(folder.uri.fsPath, p);
  }
  try {
    return new TextDecoder().decode(await vscode.workspace.fs.readFile(vscode.Uri.file(p)));
  } catch (e) {
    throw new Error(`cannot read config file ${p}: ${e instanceof Error ? e.message : String(e)}`);
  }
}

// ---------------------------------------------------------------------------
// Commands

/** Formats the selected lines, or the whole document if nothing is selected. */
async function format(editor: vscode.TextEditor): Promise<void> {
  const doc = editor.document;
  const sel = editor.selection;
  let start: number | undefined;
  let end: number | undefined;
  if (!sel.isEmpty) {
    start = sel.start.line;
    // a selection that ends at the start of a line does not include that line
    end = sel.end.character === 0 && sel.end.line > sel.start.line ? sel.end.line : sel.end.line + 1;
  }
  const f = await createFormatter(doc);
  let edit: LineEdit | undefined;
  try {
    edit = f.format(doc.getText(), start, end) as LineEdit | undefined;
  } finally {
    f.free();
  }
  if (edit) {
    const [range, text] = toTextEdit(doc, edit);
    await editor.edit((b) => b.replace(range, text));
  }
}

async function lintDocument(doc: vscode.TextDocument): Promise<void> {
  const f = await createFormatter(doc);
  let problems: Problem[];
  try {
    problems = f.lint(doc.getText()) as Problem[];
  } finally {
    f.free();
  }
  diagnostics.set(
    doc.uri,
    problems.map((p) => {
      const d = new vscode.Diagnostic(
        new vscode.Range(p.line, p.col, p.line, p.endCol),
        p.message,
        vscode.DiagnosticSeverity.Warning,
      );
      d.source = "jwrap";
      d.code = p.code;
      return d;
    }),
  );
  if (problems.length === 0) {
    vscode.window.setStatusBarMessage("jwrap: no problems found", 3000);
  }
}

// ---------------------------------------------------------------------------
// Edits

/**
 * Converts a line replacement into a range and its new text. Line breaks are written as "\n";
 * VS Code converts them to the document's line ending.
 */
function toTextEdit(doc: vscode.TextDocument, e: LineEdit): [vscode.Range, string] {
  if (e.end < doc.lineCount) {
    // the replaced lines are followed by another line: replace them with their line breaks
    return [new vscode.Range(e.start, 0, e.end, 0), e.lines.map((l) => l + "\n").join("")];
  }
  // the replaced lines reach the last line, which has no line break after it
  const last = doc.lineAt(doc.lineCount - 1).range.end;
  if (e.start >= doc.lineCount) {
    return [new vscode.Range(last, last), e.lines.map((l) => "\n" + l).join("")];
  }
  if (e.lines.length === 0 && e.start > 0) {
    // removing lines up to the end: also remove the line break before them
    return [new vscode.Range(doc.lineAt(e.start - 1).range.end, last), ""];
  }
  return [new vscode.Range(new vscode.Position(e.start, 0), last), e.lines.join("\n")];
}
