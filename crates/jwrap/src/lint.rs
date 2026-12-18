//! O4: checking (docs/requirements.md §3). Reports problems without changing the text.

use crate::config::{Rules, is_ws};
use crate::parse::analyze;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// The line is wider than the width (hanging punctuation excepted).
    Width,
    /// A character that must not begin a line begins one.
    LineStart,
    /// A character that must not end a line ends one.
    LineEnd,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Code::Width => "width",
            Code::LineStart => "line-start",
            Code::LineEnd => "line-end",
        }
    }
}

/// Lines are 0-based; columns are byte offsets (end_col is exclusive).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: usize,
    pub col: usize,
    pub end_col: usize,
    pub code: Code,
    pub message: String,
}

/// Whether the line is wider than the width (hanging punctuation is allowed).
pub fn over_width(line: &str, r: &Rules) -> bool {
    let t = line.trim_end_matches(is_ws);
    let w = r.str_width(t);
    if w <= r.width() {
        return false;
    }
    match t.chars().last() {
        Some(c) if r.hang() && r.is_hangable(c) => w - r.char_width(c) > r.width(),
        _ => true,
    }
}

pub fn lint(lines: &[String], r: &Rules) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let info = analyze(line, r);
        if info.blank {
            continue;
        }
        let t = line.trim_end_matches(is_ws);

        if over_width(line, r) {
            // from where the line first exceeds the width to the end of the line
            let mut col = 0;
            let mut start = t.len();
            let ts = r.cfg.tabstop.max(1);
            for (b, c) in t.char_indices() {
                col = if c == '\t' {
                    (col / ts + 1) * ts
                } else {
                    col + r.char_width(c)
                };
                if col > r.width() {
                    start = b;
                    break;
                }
            }
            out.push(Diagnostic {
                line: i,
                col: start,
                end_col: t.len(),
                code: Code::Width,
                message: format!(
                    "line is {} columns wide, over the limit of {}",
                    r.str_width(t),
                    r.width()
                ),
            });
        }

        // ASCII symbols often begin lines in paths and commands, so they are not checked
        if let Some(c) = line[info.body_start..].chars().next() {
            if !c.is_ascii() && r.is_start_forbidden(c) {
                out.push(Diagnostic {
                    line: i,
                    col: info.body_start,
                    end_col: info.body_start + c.len_utf8(),
                    code: Code::LineStart,
                    message: format!("\"{c}\" must not begin a line"),
                });
            }
        }
        if let Some(c) = t.chars().last() {
            if !c.is_ascii() && r.is_end_forbidden(c) {
                out.push(Diagnostic {
                    line: i,
                    col: t.len() - c.len_utf8(),
                    end_col: t.len(),
                    code: Code::LineEnd,
                    message: format!("\"{c}\" must not end a line"),
                });
            }
        }
    }
    out
}
