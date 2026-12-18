//! jwrap: formats plain text containing Japanese by display width, with kinsoku (line-breaking) rules.
//!
//! ```
//! use jwrap::{format_text, Config, Rules};
//!
//! let rules = Rules::new(Config { width: 20, ..Config::default() }).unwrap();
//! let out = format_text("(1) 受付開始の直後に予約画面の表示が遅くなる。", &rules);
//! assert_eq!(out, "(1) 受付開始の直後に\n    予約画面の表示が\n    遅くなる。");
//! ```
//!
//! - Formatting ([`format_text`], [`format_range`], [`reflow_from`], [`align_right`]) and
//!   checking ([`lint`]) live at the crate root.
//! - Operations used while writing in an editor (line breaks, reflow that follows typing)
//!   live in [`edit`].
//!
//! See docs/requirements.md in the repository for the specification.

mod config;
pub mod edit;
mod lint;
mod ops;
mod parse;
mod wrap;

pub use config::{Config, Hang, Rules};
pub use lint::{Code, Diagnostic, lint};
pub use ops::{Cursor, Outcome, align_right, format_range, reflow_from};

/// Formats a whole document (O1). Line endings become LF; a trailing newline is kept if the input had one.
pub fn format_text(text: &str, r: &Rules) -> String {
    let trailing = text.ends_with('\n');
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut out = format_range(&lines, 0, lines.len(), None, r)
        .lines
        .join("\n");
    if trailing && !out.is_empty() {
        out.push('\n');
    }
    out
}
