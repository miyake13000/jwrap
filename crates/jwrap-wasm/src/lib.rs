//! jwrap-wasm: jwrap for JavaScript (the VS Code extension), through WebAssembly.
//!
//! Positions follow the VS Code API: lines are 0-based and columns are UTF-16 code units.
//! The text is passed whole; results are line-range replacements, so that the caller can
//! turn them into a single edit.
//!
//! The functions below `Formatter` are plain Rust, so they can be tested with `cargo test`;
//! `Formatter` only converts their arguments and results to and from JavaScript values.

use jwrap::edit::{ColumnUnit, diff, from_byte_col};
use jwrap::{Config, Hang, Rules, format_range, lint};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

/// Options from the editor settings. Omitted values take the defaults.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Options {
    pub width: Option<usize>,
    /// "over" or "off"
    pub hang: Option<String>,
    pub ambiwidth: Option<usize>,
    /// Contents of the config file (JSON), the same format as `jwrap --config`.
    /// Its width, hang and ambiwidth take precedence over the values above.
    pub config: Option<String>,
}

/// Replace lines `start..end` (0-based, end exclusive) with `lines`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct LineEdit {
    pub start: usize,
    pub end: usize,
    pub lines: Vec<String>,
}

/// A lint problem. Columns are UTF-16 code units; `end_col` is exclusive.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub line: usize,
    pub col: usize,
    pub end_col: usize,
    pub code: &'static str,
    pub message: String,
}

/// Builds the rules: config file > options > defaults.
pub fn rules_from(opts: &Options) -> Result<Rules, String> {
    let (mut cfg, in_file) = match &opts.config {
        Some(text) => {
            let value: serde_json::Value =
                serde_json::from_str(text).map_err(|e| format!("invalid config file: {e}"))?;
            let keys: Vec<String> = value
                .as_object()
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default();
            let cfg: Config =
                serde_json::from_value(value).map_err(|e| format!("invalid config file: {e}"))?;
            (cfg, keys)
        }
        None => (Config::default(), Vec::new()),
    };
    let from_file = |k: &str| in_file.iter().any(|x| x == k);
    if let (Some(w), false) = (opts.width, from_file("width")) {
        cfg.width = w;
    }
    if let (Some(h), false) = (&opts.hang, from_file("hang")) {
        cfg.hang = match h.as_str() {
            "over" => Hang::Over,
            "off" => Hang::Off,
            _ => return Err(format!("hang must be \"over\" or \"off\": {h:?}")),
        };
    }
    if let (Some(a), false) = (opts.ambiwidth, from_file("ambiwidth")) {
        cfg.ambiwidth = a;
    }
    Rules::new(cfg)
}

fn split(text: &str) -> Vec<String> {
    text.lines().map(str::to_string).collect()
}

/// Formats lines `start..end` (default: the whole text). `None` if nothing changes.
pub fn format_lines(
    text: &str,
    start: Option<usize>,
    end: Option<usize>,
    rules: &Rules,
) -> Option<LineEdit> {
    let lines = split(text);
    let n = lines.len();
    let end = end.unwrap_or(n).min(n);
    let start = start.unwrap_or(0).min(end);
    let out = format_range(&lines, start, end, None, rules);
    diff(&lines, &out.lines).map(|e| LineEdit {
        start: e.start,
        end: e.end,
        lines: e.lines,
    })
}

/// Checks the text for over-width lines and kinsoku violations.
pub fn lint_lines(text: &str, rules: &Rules) -> Vec<Problem> {
    let lines = split(text);
    lint(&lines, rules)
        .into_iter()
        .map(|d| {
            let l = &lines[d.line];
            Problem {
                line: d.line,
                col: from_byte_col(l, d.col, ColumnUnit::Utf16),
                end_col: from_byte_col(l, d.end_col, ColumnUnit::Utf16),
                code: d.code.as_str(),
                message: d.message,
            }
        })
        .collect()
}

/// jwrap with fixed rules, for JavaScript. Create one per settings change and reuse it.
#[wasm_bindgen]
pub struct Formatter {
    rules: Rules,
}

#[wasm_bindgen]
impl Formatter {
    /// `options`: `{ width?, hang?, ambiwidth?, config? }` (see `Options`).
    #[wasm_bindgen(constructor)]
    pub fn new(options: JsValue) -> Result<Formatter, JsError> {
        let opts: Options = if options.is_undefined() || options.is_null() {
            Options::default()
        } else {
            serde_wasm_bindgen::from_value(options).map_err(|e| JsError::new(&e.to_string()))?
        };
        let rules = rules_from(&opts).map_err(|e| JsError::new(&e))?;
        Ok(Formatter { rules })
    }

    /// Formats lines `start..end` (default: all). Returns `{ start, end, lines }`, or
    /// `undefined` if nothing changes.
    pub fn format(
        &self,
        text: &str,
        start: Option<usize>,
        end: Option<usize>,
    ) -> Result<JsValue, JsError> {
        to_js(&format_lines(text, start, end, &self.rules))
    }

    /// Returns `[{ line, col, endCol, code, message }]`.
    pub fn lint(&self, text: &str) -> Result<JsValue, JsError> {
        to_js(&lint_lines(text, &self.rules))
    }

    /// Maximum line width in effect (after the config file is applied).
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> usize {
        self.rules.width()
    }

    /// Whether punctuation may hang past the width.
    #[wasm_bindgen(getter)]
    pub fn hang(&self) -> bool {
        self.rules.hang()
    }
}

fn to_js<T: Serialize>(v: &T) -> Result<JsValue, JsError> {
    serde_wasm_bindgen::to_value(v).map_err(|e| JsError::new(&e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(width: usize, config: Option<&str>) -> Options {
        Options {
            width: Some(width),
            config: config.map(str::to_string),
            ..Options::default()
        }
    }

    #[test]
    fn config_file_takes_precedence_over_options() {
        let r = rules_from(&opts(30, Some(r#"{ "width": 20 }"#))).unwrap();
        assert_eq!(r.width(), 20);
        // a field missing from the file keeps the option, not the default
        let r = rules_from(&opts(30, Some(r#"{ "hangable": "、。" }"#))).unwrap();
        assert_eq!(r.width(), 30);
    }

    #[test]
    fn invalid_options_are_errors() {
        assert!(rules_from(&opts(70, Some("{ \"width\": "))).is_err());
        assert!(rules_from(&opts(70, Some(r#"{ "unknown": 1 }"#))).is_err());
        let o = Options {
            hang: Some("yes".into()),
            ..Options::default()
        };
        assert!(rules_from(&o).is_err());
    }

    #[test]
    fn format_returns_changed_lines_only() {
        let r = rules_from(&opts(20, None)).unwrap();
        let text = "前の行\n(1) 受付開始の直後に予約画面の表示が遅くなる。\n後の行\n";
        let e = format_lines(text, Some(1), Some(2), &r).unwrap();
        assert_eq!(
            e,
            LineEdit {
                start: 1,
                end: 2,
                lines: vec![
                    "(1) 受付開始の直後に".into(),
                    "    予約画面の表示が".into(),
                    "    遅くなる。".into(),
                ],
            }
        );
        assert_eq!(format_lines("短い行\n", None, None, &r), None);
    }

    #[test]
    fn lint_columns_are_utf16() {
        let r = rules_from(&opts(10, None)).unwrap();
        // The line goes over the width at "お". "𠮷" is one character but two UTF-16 code
        // units, so "お" is at UTF-16 column 6 (character 5, byte 16).
        let p = lint_lines("𠮷あいうえおかきくけこ\n", &r);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].code, "width");
        assert_eq!((p[0].line, p[0].col), (0, 6));
    }
}
