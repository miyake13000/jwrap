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

/** Rules in effect for an enabled document. */
interface DocState {
  width: number;
  hang: boolean;
}

let diagnostics: vscode.DiagnosticCollection;
/** Documents where jwrap is enabled, by URI. */
const enabled = new Map<string, DocState>();
let statusBar: vscode.StatusBarItem;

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
    vscode.workspace.onDidCloseTextDocument((doc) => {
      diagnostics.delete(doc.uri);
      enabled.delete(doc.uri.toString());
    }),
    vscode.commands.registerTextEditorCommand("jwrap.enable", (editor) => run(() => enable(editor.document))),
    vscode.commands.registerTextEditorCommand("jwrap.disable", (editor) => run(async () => disable(editor.document))),
    // the ruler: keep it on every line of enabled documents
    vscode.window.onDidChangeVisibleTextEditors(() => updateAllRulers()),
    vscode.workspace.onDidChangeTextDocument((e) => {
      if (e.contentChanges.length > 0 && enabled.has(e.document.uri.toString())) {
        updateRulers(e.document);
      }
    }),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration("jwrap")) {
        for (const doc of vscode.workspace.textDocuments) {
          if (enabled.has(doc.uri.toString())) {
            run(() => enable(doc));
          }
        }
      }
    }),
    vscode.window.onDidChangeActiveTextEditor(() => updateStatusBar()),
  );
  statusBar = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100);
  context.subscriptions.push(statusBar, { dispose: disposeRulerTypes });
}

export function deactivate(): void {}

// ---------------------------------------------------------------------------
// Enabling

/** Enables jwrap in the document, or reads the settings again if it is already enabled. */
async function enable(doc: vscode.TextDocument): Promise<void> {
  const f = await createFormatter(doc);
  try {
    enabled.set(doc.uri.toString(), { width: f.width, hang: f.hang });
  } finally {
    f.free();
  }
  updateRulers(doc);
  updateStatusBar();
}

function disable(doc: vscode.TextDocument): void {
  enabled.delete(doc.uri.toString());
  updateRulers(doc);
  updateStatusBar();
}

function updateStatusBar(): void {
  const doc = vscode.window.activeTextEditor?.document;
  const st = doc && enabled.get(doc.uri.toString());
  if (st) {
    statusBar.text = `jwrap ${st.width}`;
    statusBar.tooltip = "jwrap is enabled in this document (click to disable)";
    statusBar.command = "jwrap.disable";
    statusBar.show();
  } else {
    statusBar.hide();
  }
}

// ---------------------------------------------------------------------------
// Ruler
//
// VS Code's own ruler (editor.rulers) is a setting and cannot differ per document, so the
// ruler is drawn with decorations: every line gets an empty "after" element positioned
// absolutely at the width, measured from the start of the line in "ch" (the width of a
// half-width character, the same unit editor.rulers uses). CSS is passed through
// textDecoration, a widely used but unofficial way to set arbitrary CSS on a decoration.

const rulerTypes = new Map<string, vscode.TextEditorDecorationType>();

function rulerType(width: number, hang: boolean): vscode.TextEditorDecorationType {
  const key = `${width}:${hang}`;
  let t = rulerTypes.get(key);
  if (!t) {
    const line = "border-left: 1px solid var(--vscode-editorRuler-foreground);";
    // with hanging punctuation, also shade the two columns punctuation may hang into
    const band = hang
      ? "width: 2ch; background-color: color-mix(in srgb, var(--vscode-editorRuler-foreground) 15%, transparent);"
      : "width: 0;";
    t = vscode.window.createTextEditorDecorationType({
      after: {
        contentText: "",
        textDecoration: `none; position: absolute; top: 0; height: 100%; left: ${width}ch; ${line} ${band} pointer-events: none;`,
      },
      rangeBehavior: vscode.DecorationRangeBehavior.ClosedClosed,
    });
    rulerTypes.set(key, t);
  }
  return t;
}

function disposeRulerTypes(): void {
  for (const t of rulerTypes.values()) {
    t.dispose();
  }
  rulerTypes.clear();
}

function updateRulers(doc: vscode.TextDocument): void {
  for (const editor of vscode.window.visibleTextEditors) {
    if (editor.document === doc) {
      updateRuler(editor);
    }
  }
}

function updateAllRulers(): void {
  for (const editor of vscode.window.visibleTextEditors) {
    updateRuler(editor);
  }
}

function updateRuler(editor: vscode.TextEditor): void {
  const st = enabled.get(editor.document.uri.toString());
  const want = st && rulerType(st.width, st.hang);
  for (const t of rulerTypes.values()) {
    if (t !== want) {
      editor.setDecorations(t, []);
    }
  }
  if (want) {
    const doc = editor.document;
    const ranges: vscode.Range[] = [];
    for (let i = 0; i < doc.lineCount; i++) {
      ranges.push(new vscode.Range(i, 0, i, 0));
    }
    editor.setDecorations(want, ranges);
  }
}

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
