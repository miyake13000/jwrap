//! Formatting operations O1, O2 and O5 (docs/requirements.md §3).
//!
//! Every operation takes all lines of the document and returns the changed lines. A position
//! passed in (such as the cursor) is mapped to the same place in the result.
//! Lines are 0-based; columns are byte offsets.

use crate::config::{Rules, is_ws};
use crate::parse::{LineInfo, Note, Para, para_at, parse, parse_with};
use crate::wrap::{needs_space, wrap};

/// A position in a document: 0-based line, and byte offset from the start of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub line: usize,
    pub col: usize,
}

/// The result of an operation. `cursor` is the given position mapped into the new lines.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub lines: Vec<String>,
    pub cursor: Option<Cursor>,
}

pub(crate) fn floor_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub(crate) fn spaces(n: usize) -> String {
    " ".repeat(n)
}

/// Prefix of the first line of a paragraph: quote, indentation normalized to spaces, and marker.
fn first_prefix(line: &str, info: &LineInfo) -> String {
    let mut p = info.quote.clone();
    p.push_str(&spaces(info.lead_width - info.quote_width));
    p.push_str(&line[info.body_start..info.content_start]);
    p
}

/// Prefix of the second and later lines.
fn cont_prefix(info: &LineInfo, hang: usize) -> String {
    let mut p = info.quote.clone();
    p.push_str(&spaces(hang.saturating_sub(info.quote_width)));
    p
}

pub(crate) fn indent_prefix(info: &LineInfo, width: usize) -> String {
    cont_prefix(info, width)
}

/// O2/O3: reflows from line `from` to the end of its paragraph.
pub fn reflow_from(lines: &[String], from: usize, cursor: Option<Cursor>, r: &Rules) -> Outcome {
    reflow_from_with(lines, from, cursor, r, None)
}

/// On line `force`, look for a note even if it does not end at the width (for the line being edited; see [`parse_with`]).
pub(crate) fn reflow_from_with(
    lines: &[String],
    from: usize,
    cursor: Option<Cursor>,
    r: &Rules,
    force: Option<usize>,
) -> Outcome {
    let unchanged = Outcome {
        lines: lines.to_vec(),
        cursor,
    };
    let (infos, blocks) = parse_with(lines, r, force);
    let Some(p) = para_at(&blocks, from) else {
        return unchanged;
    };
    reflow_para_range(lines, &infos, p, from, cursor, r)
}

fn reflow_para_range(
    lines: &[String],
    infos: &[LineInfo],
    p: Para,
    from: usize,
    cursor: Option<Cursor>,
    r: &Rules,
) -> Outcome {
    let head = &infos[p.start];
    let fp = if from == p.start {
        first_prefix(&lines[p.start], head)
    } else {
        cont_prefix(head, p.hang)
    };
    let cp = cont_prefix(head, p.hang);

    // join the body text
    let mut content: Vec<char> = Vec::new();
    let mut cursor_off: Option<usize> = None;
    let note: Option<(Note, &str)> = p
        .note
        .map(|n| (n, lines[n.line][n.start..].trim_end_matches(is_ws)));
    let mut cursor_in_note: Option<usize> = None;
    for i in from..p.end {
        let line = &lines[i];
        let b = if i == p.start {
            infos[i].content_start
        } else {
            infos[i].body_start
        };
        // on the note line, the body ends at the gap before the note
        let mut e = line.len();
        if let Some((n, _)) = note.filter(|(n, _)| n.line == i) {
            if let Some(c) = cursor.filter(|c| c.line == i) {
                // on a note-only line, a cursor in the indentation moves to the start of the note
                if c.col >= n.start || n.body_end.is_none() {
                    cursor_in_note = Some(floor_boundary(line, c.col).saturating_sub(n.start));
                }
            }
            match n.body_end {
                Some(g) => e = n.start.max(g),
                None => continue,
            }
        }
        let b = b.min(e);
        let mut text = line[b..e].trim_end_matches(is_ws);
        // keep trailing whitespace before the cursor, so that spaces just typed are not removed
        if let Some(c) = cursor.filter(|c| c.line == i) {
            let col = floor_boundary(line, c.col);
            if col > b + text.len() && col <= e {
                text = &line[b..col];
            }
        }
        if let (Some(&last), Some(first)) = (content.last(), text.chars().next()) {
            if needs_space(r, last, first) {
                content.push(' ');
            }
        }
        if let Some(c) = cursor.filter(|c| c.line == i) {
            let col = floor_boundary(line, c.col);
            let upto = if col <= b {
                0
            } else {
                (col - b).min(text.len())
            };
            let upto = floor_boundary(text, upto);
            cursor_off = Some(content.len() + text[..upto].chars().count());
        }
        content.extend(text.chars().map(|c| if c == '\t' { ' ' } else { c }));
    }

    let wrapped = wrap(r, &content, &fp, &cp);
    let mut new_lines = wrapped.lines.clone();
    let note_pos = note.map(|(_, text)| attach_note(&mut new_lines, &head.quote, text, r));
    let old_len = p.end - from;
    let new_len = new_lines.len();

    let mut out: Vec<String> = Vec::with_capacity(lines.len() + new_len);
    out.extend_from_slice(&lines[..from]);
    out.extend(new_lines);
    out.extend_from_slice(&lines[p.end..]);

    let cursor = cursor.map(|c| {
        if let (Some(off), Some((li, col))) = (cursor_in_note, note_pos) {
            Cursor {
                line: from + li,
                col: col + off,
            }
        } else if let Some(off) = cursor_off {
            let (li, col) = wrapped.locate(&content, off);
            Cursor {
                line: from + li,
                col,
            }
        } else if c.line >= p.end {
            Cursor {
                line: c.line + new_len - old_len,
                col: c.col,
            }
        } else {
            c
        }
    });
    Outcome { lines: out, cursor }
}

/// Appends a note to reflowed lines: at the right edge of the last line if two spaces and the
/// note fit there, otherwise right-aligned on a line of its own. Returns the note's (line, byte offset).
pub(crate) fn attach_note(
    lines: &mut Vec<String>,
    quote: &str,
    note: &str,
    r: &Rules,
) -> (usize, usize) {
    const GAP: usize = 2;
    let width = r.width();
    let nw = r.str_width(note);
    let lone = || {
        let q = quote.trim_end();
        let q = if q.is_empty() { "" } else { quote };
        format!(
            "{q}{}{note}",
            spaces(width.saturating_sub(r.str_width(q) + nw))
        )
    };
    match lines.last_mut() {
        // a paragraph with no body (only a note)
        Some(last) if last[r.quote_len(last)..].trim_matches(is_ws).is_empty() => {
            *last = lone();
        }
        Some(last) if r.str_width(last) + GAP + nw <= width => {
            let pad = width - r.str_width(last) - nw;
            last.push_str(&spaces(pad));
            last.push_str(note);
        }
        _ => lines.push(lone()),
    }
    let li = lines.len() - 1;
    (li, lines[li].len() - note.len())
}

/// O1: formats every paragraph in lines start..end (end exclusive).
/// Lines outside the range are ignored, so paragraphs are cut at the range boundaries.
pub fn format_range(
    lines: &[String],
    start: usize,
    end: usize,
    cursor: Option<Cursor>,
    r: &Rules,
) -> Outcome {
    let end = end.min(lines.len());
    let start = start.min(end);
    let mut sub: Vec<String> = lines[start..end].to_vec();
    let mut sub_cursor = cursor
        .filter(|c| start <= c.line && c.line < end)
        .map(|c| Cursor {
            line: c.line - start,
            col: c.col,
        });

    // formatting from the last paragraph backwards keeps the line numbers of earlier ones valid
    let (_, blocks) = parse(&sub, r);
    let starts: Vec<usize> = blocks
        .iter()
        .filter_map(|b| match b {
            crate::parse::Block::Para(p) => Some(p.start),
            _ => None,
        })
        .collect();
    for &s in starts.iter().rev() {
        let o = reflow_from(&sub, s, sub_cursor, r);
        sub = o.lines;
        sub_cursor = o.cursor;
    }

    let delta = sub.len() as isize - (end - start) as isize;
    let mut out = Vec::with_capacity(lines.len());
    out.extend_from_slice(&lines[..start]);
    out.extend(sub);
    out.extend_from_slice(&lines[end..]);

    let cursor = cursor.map(|c| {
        if let Some(sc) = sub_cursor {
            Cursor {
                line: sc.line + start,
                col: sc.col,
            }
        } else if c.line >= end {
            Cursor {
                line: (c.line as isize + delta) as usize,
                col: c.col,
            }
        } else {
            c
        }
    });
    Outcome { lines: out, cursor }
}

/// O5: right-aligns the text in col..end_col of line `li` (to the end of the line if end_col is None).
pub fn align_right(
    lines: &[String],
    li: usize,
    col: usize,
    end_col: Option<usize>,
    r: &Rules,
) -> Outcome {
    let unchanged = Outcome {
        lines: lines.to_vec(),
        cursor: Some(Cursor { line: li, col }),
    };
    let Some(line) = lines.get(li) else {
        return unchanged;
    };
    let s = floor_boundary(line, col);
    let e = floor_boundary(line, end_col.unwrap_or(line.len())).max(s);
    let target = line[s..e].trim_matches(is_ws);
    if target.is_empty() {
        return unchanged;
    }
    let head = line[..s].trim_end_matches(is_ws);
    let tail = line[e..].trim_matches(is_ws);
    let mut rest = head.to_string();
    if !tail.is_empty() {
        if !rest.trim_matches(is_ws).is_empty() {
            rest.push(' ');
        }
        rest.push_str(tail);
    }

    let width = r.width();
    let info = crate::parse::analyze(line, r);
    let tw = r.str_width(target);
    // leave at least two spaces before the aligned text, so that it is recognized as a note (R10)
    const GAP: usize = 2;

    let rest_empty = rest[r.quote_len(&rest)..].trim_matches(is_ws).is_empty();
    let lone = |q: &str| -> String {
        let qw = r.str_width(q);
        format!("{q}{}{target}", spaces(width.saturating_sub(qw + tw)))
    };

    let mut out = lines.to_vec();
    let (new_cursor_line, new_line_text);
    if rest_empty {
        let l = lone(&info.quote);
        out[li] = l.clone();
        new_cursor_line = li;
        new_line_text = l;
    } else {
        let rw = r.str_width(&rest);
        if rw + GAP + tw <= width {
            let l = format!("{rest}{}{target}", spaces(width - rw - tw));
            out[li] = l.clone();
            new_cursor_line = li;
            new_line_text = l;
        } else {
            out[li] = rest;
            let l = lone(&info.quote);
            out.insert(li + 1, l.clone());
            new_cursor_line = li + 1;
            new_line_text = l;
        }
    }
    let col = new_line_text.len() - target.len();
    Outcome {
        lines: out,
        cursor: Some(Cursor {
            line: new_cursor_line,
            col,
        }),
    }
}
