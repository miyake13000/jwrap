//! Line analysis, paragraph detection (docs/requirements.md §2.2, §2.3, §2.6) and notes (R10).

use crate::config::{Rules, is_ws};

/// The analysis of one line. All positions are byte offsets.
#[derive(Debug, Clone)]
pub struct LineInfo {
    /// The line has only whitespace (and a quote prefix).
    pub blank: bool,
    /// The quote prefix as written (`> ` and so on).
    pub quote: String,
    /// Key for comparing quote depth (the `>` characters only).
    pub quote_key: String,
    pub quote_width: usize,
    /// Width of the quote prefix plus indentation.
    pub lead_width: usize,
    /// End of the indentation (start of the body).
    pub body_start: usize,
    /// End of the marker and the whitespace after it; equals body_start if there is no marker.
    pub content_start: usize,
    pub has_marker: bool,
    /// Width up to the text after the marker (a candidate hanging indent).
    pub marker_width: usize,
    /// The note at the end of the line (R10): (end of body = start of gap, start of note).
    pub note: Option<(usize, usize)>,
    /// The line may hold only a note: after the indentation there is a single piece of text
    /// ending at the width. Whether it really is a note is decided by [`parse`] from the lines
    /// around it.
    pub lone_note: bool,
}

pub fn analyze(line: &str, r: &Rules) -> LineInfo {
    analyze_with(line, r, false)
}

/// If `force` is true, look for a note even if it does not end at the width (for the line being edited).
pub fn analyze_with(line: &str, r: &Rules, force: bool) -> LineInfo {
    let qlen = r.quote_len(line);
    let quote = &line[..qlen];
    let quote_width = r.str_width(quote);

    // indentation
    let mut col = quote_width;
    let mut body_start = line.len();
    let ts = r.cfg.tabstop.max(1);
    for (i, c) in line[qlen..].char_indices() {
        if c == '\t' {
            col = (col / ts + 1) * ts;
        } else if is_ws(c) {
            col += r.char_width(c);
        } else {
            body_start = qlen + i;
            break;
        }
    }
    let lead_width = col;
    let blank = line[body_start..].chars().all(is_ws);

    // list markers (up to three in a row)
    let mut pos = body_start;
    let mut has_marker = false;
    if !blank {
        for _ in 0..3 {
            match r.marker_len(&line[pos..]) {
                Some(n) => {
                    has_marker = true;
                    pos += n;
                    pos += line[pos..]
                        .char_indices()
                        .find(|&(_, c)| !is_ws(c))
                        .map_or(line.len() - pos, |(i, _)| i);
                }
                None => break,
            }
        }
    }
    let content_start = pos;
    let marker_width = lead_width + r.str_width_from(&line[body_start..content_start], lead_width);

    let trimmed = line.trim_end_matches(is_ws);
    let at_edge = force || r.str_width(trimmed) == r.width();
    let note = if blank || !at_edge {
        None
    } else {
        last_gap(&line[content_start..trimmed.len()])
            .map(|(g, n)| (content_start + g, content_start + n))
    };
    let lone_note = !blank
        && at_edge
        && !has_marker
        && note.is_none()
        && last_gap(&line[body_start..trimmed.len()]).is_none()
        && lead_width >= r.width() / 2;

    LineInfo {
        blank,
        quote: quote.to_string(),
        quote_key: quote.chars().filter(|&c| c == '>').collect(),
        quote_width,
        lead_width,
        body_start,
        content_start,
        has_marker,
        marker_width,
        note,
        lone_note,
    }
}

/// The last run of two or more whitespace characters: (start, end). `s` must not end with whitespace.
fn last_gap(s: &str) -> Option<(usize, usize)> {
    let mut found = None;
    let mut run_start = None;
    let mut run = 0;
    for (i, c) in s.char_indices() {
        if is_ws(c) {
            if run == 0 {
                run_start = Some(i);
            }
            run += 1;
        } else {
            if run >= 2 {
                found = run_start.map(|st| (st, i));
            }
            run = 0;
        }
    }
    found
}

/// A paragraph. Lines are 0-based; `end` is exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Para {
    pub start: usize,
    pub end: usize,
    /// Indentation width of the second and later lines, including the quote prefix.
    pub hang: usize,
    /// The note at the end of the paragraph. A paragraph ends at the line with its note.
    pub note: Option<Note>,
}

/// A right-aligned note (R10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Note {
    /// The line with the note.
    pub line: usize,
    /// Start of the note (byte offset).
    pub start: usize,
    /// End of the body on the same line (byte offset), or None on a note-only line.
    pub body_end: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    Blank(usize),
    Para(Para),
}

/// Splits a document into blank lines and paragraphs.
pub fn parse(lines: &[String], r: &Rules) -> (Vec<LineInfo>, Vec<Block>) {
    parse_with(lines, r, None)
}

/// On line `force`, look for a note even if it does not end at the width (for the line being edited).
pub fn parse_with(
    lines: &[String],
    r: &Rules,
    force: Option<usize>,
) -> (Vec<LineInfo>, Vec<Block>) {
    let infos: Vec<LineInfo> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| analyze_with(l, r, force == Some(i)))
        .collect();
    let n = infos.len();
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < n {
        let first = &infos[i];
        if first.blank {
            blocks.push(Block::Blank(i));
            i += 1;
            continue;
        }
        if first.lone_note {
            // a note-only line not attached to a previous paragraph
            blocks.push(Block::Para(Para {
                start: i,
                end: i + 1,
                hang: first.lead_width,
                note: Some(Note {
                    line: i,
                    start: first.body_start,
                    body_end: None,
                }),
            }));
            i += 1;
            continue;
        }
        let candidate = |j: usize| -> bool {
            j < n
                && !infos[j].blank
                && !infos[j].has_marker
                && infos[j].quote_key == first.quote_key
        };
        // R5/R6: derive the hanging indent from the marker; follow an existing second line if its indent is reasonable
        let hang = if first.note.is_some() {
            first.marker_width
        } else if first.has_marker {
            if candidate(i + 1)
                && infos[i + 1].lead_width > first.lead_width
                && infos[i + 1].lead_width <= first.marker_width
            {
                infos[i + 1].lead_width
            } else {
                first.marker_width
            }
        } else if candidate(i + 1) && infos[i + 1].lead_width <= first.lead_width {
            infos[i + 1].lead_width
        } else {
            first.lead_width
        };
        // the paragraph ends at the line with a note
        let mut j = i + 1;
        let mut note = first.note.map(|(g, s)| Note {
            line: i,
            start: s,
            body_end: Some(g),
        });
        while note.is_none() && candidate(j) && infos[j].lead_width == hang {
            note = infos[j].note.map(|(g, s)| Note {
                line: j,
                start: s,
                body_end: Some(g),
            });
            j += 1;
        }
        // a note-only line right after the paragraph is its note
        if note.is_none()
            && j < n
            && infos[j].lone_note
            && infos[j].quote_key == first.quote_key
            && infos[j].lead_width >= hang + 2
        {
            note = Some(Note {
                line: j,
                start: infos[j].body_start,
                body_end: None,
            });
            j += 1;
        }
        blocks.push(Block::Para(Para {
            start: i,
            end: j,
            hang,
            note,
        }));
        i = j;
    }
    (infos, blocks)
}

/// The paragraph containing line `line`.
pub fn para_at(blocks: &[Block], line: usize) -> Option<Para> {
    blocks.iter().find_map(|b| match b {
        Block::Para(p) if p.start <= line && line < p.end => Some(*p),
        _ => None,
    })
}
