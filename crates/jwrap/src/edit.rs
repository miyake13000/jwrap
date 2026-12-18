//! Editing operations shared by all editors (O2 and O3 in docs/requirements.md §3).
//!
//! Formatting itself lives at the crate root. This module holds the operations used while
//! the user is writing in an editor, and helpers for talking to editors. To behave the same
//! in every editor, it contains nothing editor-specific (key mappings, undo, display settings).
//!
//! Positions are passed as [`Cursor`] (byte columns). For editors that count columns
//! differently, convert with [`to_byte_col`] and [`from_byte_col`].

use crate::config::{Rules, is_ws};
use crate::ops::{Cursor, Outcome, floor_boundary, indent_prefix, reflow_from, reflow_from_with};
use crate::parse::{LineInfo, analyze, para_at, parse};
use crate::wrap::{first_unit_width, needs_space};

/// The unit an editor counts columns in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnUnit {
    /// UTF-8 bytes (Neovim, ...)
    Byte,
    /// UTF-16 code units (VSCode, LSP, ...)
    Utf16,
    /// Unicode scalar values (characters)
    Char,
}

/// Converts column `col`, counted in `unit`, to a byte offset in `line`. Values past the end clamp to the end.
pub fn to_byte_col(line: &str, col: usize, unit: ColumnUnit) -> usize {
    match unit {
        ColumnUnit::Byte => floor_boundary(line, col),
        ColumnUnit::Char => line.char_indices().nth(col).map_or(line.len(), |(i, _)| i),
        ColumnUnit::Utf16 => {
            let mut n = 0;
            for (i, c) in line.char_indices() {
                if n >= col {
                    return i;
                }
                n += c.len_utf16();
            }
            line.len()
        }
    }
}

/// Converts byte offset `byte` in `line` to a column counted in `unit`.
pub fn from_byte_col(line: &str, byte: usize, unit: ColumnUnit) -> usize {
    let head = &line[..floor_boundary(line, byte)];
    match unit {
        ColumnUnit::Byte => head.len(),
        ColumnUnit::Char => head.chars().count(),
        ColumnUnit::Utf16 => head.encode_utf16().count(),
    }
}

/// A change between two versions: replace lines start..end with `lines`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub lines: Vec<String>,
}

/// Finds the smallest range of changed lines, or `None` if nothing changed.
pub fn diff(old: &[String], new: &[String]) -> Option<Edit> {
    let mut s = 0;
    while s < old.len() && s < new.len() && old[s] == new[s] {
        s += 1;
    }
    if s == old.len() && s == new.len() {
        return None;
    }
    let mut eo = old.len();
    let mut en = new.len();
    while eo > s && en > s && old[eo - 1] == new[en - 1] {
        eo -= 1;
        en -= 1;
    }
    Some(Edit {
        start: s,
        end: eo,
        lines: new[s..en].to_vec(),
    })
}

/// O2: breaks the line at the cursor and reflows from the new line to the end of the paragraph.
pub fn newline(lines: &[String], cur: Cursor, r: &Rules) -> Outcome {
    if lines.is_empty() {
        return Outcome {
            lines: vec![String::new(), String::new()],
            cursor: Some(Cursor { line: 1, col: 0 }),
        };
    }
    let li = cur.line.min(lines.len() - 1);
    let (infos, blocks) = parse(lines, r);
    let line = &lines[li];
    let info = &infos[li];
    let col = floor_boundary(line, cur.col);

    let splice = |before: String, after_line: String| -> Vec<String> {
        let mut out = Vec::with_capacity(lines.len() + 1);
        out.extend_from_slice(&lines[..li]);
        out.push(before);
        out.push(after_line);
        out.extend_from_slice(&lines[li + 1..]);
        out
    };

    let Some(p) = para_at(&blocks, li) else {
        // blank line: just break it
        let before = line[..col].trim_end_matches(is_ws).to_string();
        let after = line[col..].trim_start_matches(is_ws);
        let indent = if info.blank {
            String::new()
        } else {
            indent_prefix(info, info.lead_width)
        };
        let new_line = format!("{indent}{after}");
        return Outcome {
            lines: splice(before, new_line),
            cursor: Some(Cursor {
                line: li + 1,
                col: indent.len(),
            }),
        };
    };

    let head = &infos[p.start];
    let b = if li == p.start {
        info.content_start
    } else {
        info.body_start
    };

    let insert_below = |at: usize, indent: String| -> Outcome {
        let mut out = Vec::with_capacity(lines.len() + 1);
        out.extend_from_slice(&lines[..=at]);
        let col = indent.len();
        out.push(indent);
        out.extend_from_slice(&lines[at + 1..]);
        Outcome {
            lines: out,
            cursor: Some(Cursor { line: at + 1, col }),
        }
    };

    // break inside the prefix: insert a blank line above and move the line down unchanged
    if col <= b {
        let mut out = Vec::with_capacity(lines.len() + 1);
        out.extend_from_slice(&lines[..li]);
        out.push(info.quote.trim_end().to_string());
        out.extend_from_slice(&lines[li..]);
        return Outcome {
            lines: out,
            cursor: Some(Cursor { line: li + 1, col }),
        };
    }

    if let Some(n) = p.note {
        // break inside the body of a line with a note: split the body only; the note stays at the end of the paragraph
        if let (true, Some(g)) = (n.line == li && col < n.start, n.body_end) {
            let col = col.min(g);
            let before = line[..col].trim_end_matches(is_ws).to_string();
            let body_after = line[col..g].trim_matches(is_ws);
            if body_after.is_empty() {
                // at the end of the body: keep the note line as is and open a line below for the next item
                return insert_below(li, indent_prefix(head, head.lead_width));
            }
            let note = line[n.start..].trim_end_matches(is_ws);
            let w = if r.marker_len(body_after).is_some() {
                head.lead_width
            } else {
                p.hang
            };
            let indent = indent_prefix(head, w);
            let cursor = Cursor {
                line: li + 1,
                col: indent.len(),
            };
            let split = splice(before, format!("{indent}{body_after}  {note}"));
            return reflow_from_with(&split, li + 1, Some(cursor), r, Some(li + 1));
        }
        // at the end of the line just above a note-only line: open a line below the note for the next item
        if n.body_end.is_none() && n.line == li + 1 && line[col..].trim_matches(is_ws).is_empty() {
            return insert_below(li + 1, indent_prefix(head, head.lead_width));
        }
    }

    let before = line[..col].trim_end_matches(is_ws).to_string();
    let after = line[col..].trim_start_matches(is_ws);

    if after.is_empty() {
        // break at the end of a line: use the first-line indent on the last line of a paragraph (for the next item), the hanging indent elsewhere
        let w = if li + 1 == p.end {
            head.lead_width
        } else {
            p.hang
        };
        let indent = indent_prefix(head, w);
        let col = indent.len();
        return Outcome {
            lines: splice(before, indent),
            cursor: Some(Cursor { line: li + 1, col }),
        };
    }

    // if the text after the break starts with a marker, it is a new item: use the first-line indent
    let w = if r.marker_len(after).is_some() {
        head.lead_width
    } else {
        p.hang
    };
    let indent = indent_prefix(head, w);
    let new_line = format!("{indent}{after}");
    let cursor = Cursor {
        line: li + 1,
        col: indent.len(),
    };
    let split = splice(before, new_line);
    reflow_from(&split, li + 1, Some(cursor), r)
}

/// O3: automatic reflow after typing or deleting.
///
/// - If the line had a note (R10) before the edit, reflow from that line and put the note back
///   at the right edge. While typing, the note drifts off the edge, so the line before the edit
///   decides whether there is a note.
/// - If line `cur.line` is wider than the width, reflow from it to the end of the paragraph.
/// - Otherwise pull up the next line only if the line before the edit (`before`, or the current
///   line if unknown) ended with an automatic break, i.e. it was too full for the first word of
///   the next line. Lines that were short to begin with (manual breaks, lines just started) are
///   left alone.
pub fn auto_wrap(lines: &[String], cur: Cursor, before: Option<&str>, r: &Rules) -> Outcome {
    let unchanged = Outcome {
        lines: lines.to_vec(),
        cursor: Some(cur),
    };
    let Some(line) = lines.get(cur.line) else {
        return unchanged;
    };
    if let Some(b) = before {
        let info = analyze(b, r);
        if info.note.is_some() || info.lone_note {
            return reflow_from_with(lines, cur.line, Some(cur), r, Some(cur.line));
        }
    }
    if crate::lint::over_width(line, r) {
        return reflow_from(lines, cur.line, Some(cur), r);
    }
    let (infos, blocks) = parse(lines, r);
    let Some(p) = para_at(&blocks, cur.line) else {
        return unchanged;
    };
    let next = cur.line + 1;
    // if the next line holds only a note, see whether the note fits back on this line
    if p.note
        .is_some_and(|n| n.body_end.is_none() && n.line == next)
    {
        return reflow_from(lines, cur.line, Some(cur), r);
    }
    if next >= p.end {
        return unchanged; // last line of the paragraph: nothing to pull up
    }
    let before = before.unwrap_or(line);
    if ended_softly(before, &lines[next], &infos[next], r) {
        reflow_from(lines, cur.line, Some(cur), r)
    } else {
        unchanged
    }
}

/// Whether the break after `line` looks automatic (the first word of the next line would not fit).
fn ended_softly(line: &str, next: &str, next_info: &LineInfo, r: &Rules) -> bool {
    let t = line.trim_end_matches(is_ws);
    let body: Vec<char> = next[next_info.body_start..]
        .trim_end_matches(is_ws)
        .chars()
        .collect();
    let (Some(last), Some(&first)) = (t.chars().last(), body.first()) else {
        return false;
    };
    let sp = usize::from(needs_space(r, last, first));
    r.str_width(t) + sp + first_unit_width(r, &body) > r.width()
}

/// Ranges of East Asian ambiguous characters (inclusive).
///
/// By default jwrap counts these characters as width 2. If the editor displays them the same
/// way (for example with Neovim's `setcellwidths()`), columns on screen match jwrap's.
/// The ranges follow the Unicode definition; the editor decides whether to leave out
/// characters whose width should not change, such as icons and box drawing.
pub fn ambiguous_ranges() -> Vec<(u32, u32)> {
    use unicode_width::UnicodeWidthChar;
    let mut out: Vec<(u32, u32)> = Vec::new();
    for cp in 0x80u32..=0x10FFFF {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        if c.width_cjk() != Some(2) || c.width() != Some(1) {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.1 + 1 == cp => last.1 = cp,
            _ => out.push((cp, cp)),
        }
    }
    out
}
