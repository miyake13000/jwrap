//! Line wrapping (docs/requirements.md §2.1).
//!
//! The body of a paragraph is joined into one string (`content`) and split into lines by width and kinsoku rules.

use crate::config::Rules;

/// The result of wrapping. `ranges[i]` is the character range of `content` on line i (end exclusive).
#[derive(Debug, Clone)]
pub struct Wrapped {
    pub lines: Vec<String>,
    pub prefix_lens: Vec<usize>,
    pub ranges: Vec<(usize, usize)>,
}

/// Whether to put a space between two lines when joining them.
/// Only between narrow characters (as between English words): this restores the space dropped at a break.
pub fn needs_space(r: &Rules, last: char, first: char) -> bool {
    r.is_narrow(last) && r.is_narrow(first)
}

/// Width of a run of narrow characters (an English word or URL), counted from `i` in direction `step`.
fn narrow_run_width(r: &Rules, c: &[char], mut i: isize, step: isize) -> usize {
    let mut w = 0;
    while i >= 0 && (i as usize) < c.len() && r.is_narrow(c[i as usize]) {
        w += r.char_width(c[i as usize]);
        i += step;
    }
    w
}

/// If a line may break just before character k of `content`, returns where the next line starts.
/// Around words of narrow characters wider than `long_word`, lines may break at spaces.
fn break_at(r: &Rules, c: &[char], k: usize, long_word: usize) -> Option<usize> {
    let n = c.len();
    debug_assert!(0 < k && k < n);
    let a = c[k - 1];
    let b = c[k];
    if b == ' ' {
        // Just before a run of spaces: break at spaces between narrow characters and drop them.
        // Spaces next to Japanese text cannot be restored when lines are joined again, so as a
        // rule do not break there.
        if a == ' ' {
            return None;
        }
        let mut e = k;
        while e < n && c[e] == ' ' {
            e += 1;
        }
        if e >= n {
            return None;
        }
        let (ln, rn) = (r.is_narrow(a), r.is_narrow(c[e]));
        if ln && rn {
            return Some(e);
        }
        // except around words too long for one line (URLs and so on)
        let long = (ln && narrow_run_width(r, c, k as isize - 1, -1) > long_word)
            || (rn && narrow_run_width(r, c, e as isize, 1) > long_word);
        if long
            && a != '\u{3000}'
            && c[e] != '\u{3000}'
            && !r.is_end_forbidden(a)
            && !r.is_start_forbidden(c[e])
        {
            return Some(e);
        }
        return None;
    }
    if a == ' ' {
        return None;
    }
    if r.char_width(b) == 0 {
        return None; // keep combining characters with the preceding character
    }
    if a == '\u{3000}' || b == '\u{3000}' {
        return None; // an ideographic space never begins or ends a line
    }
    if r.is_narrow(a) && r.is_narrow(b) {
        return None; // do not split English words, numbers, URLs and the like (R3)
    }
    if r.is_start_forbidden(b) || r.is_end_forbidden(a) {
        return None;
    }
    if a == b && r.is_inseparable(a) {
        return None;
    }
    Some(k)
}

/// Width of the first unbreakable unit (word) at the start of the string.
pub fn first_unit_width(r: &Rules, c: &[char]) -> usize {
    let mut w = 0;
    for k in 1..=c.len() {
        w += r.char_width(c[k - 1]);
        if k == c.len() || break_at(r, c, k, r.width()).is_some() {
            return w;
        }
    }
    w
}

/// Whether the text would look like the start of another block (a marker or quote) at the start of a line.
fn looks_like_new_block(r: &Rules, c: &[char], start: usize) -> bool {
    let head: String = c[start..c.len().min(start + 64)].iter().collect();
    head.starts_with('>') || r.marker_len(&head).is_some()
}

/// Wraps `content`, putting `first_prefix` before the first line and `cont_prefix` before the others.
pub fn wrap(r: &Rules, content: &[char], first_prefix: &str, cont_prefix: &str) -> Wrapped {
    let n = content.len();
    let width = r.width();
    let hang = r.hang();
    let mut out = Wrapped {
        lines: Vec::new(),
        prefix_lens: Vec::new(),
        ranges: Vec::new(),
    };
    if n == 0 {
        let line = first_prefix.trim_end().to_string();
        out.prefix_lens.push(line.len());
        out.lines.push(line);
        out.ranges.push((0, 0));
        return out;
    }

    let long_word = width.saturating_sub(r.str_width(cont_prefix));
    let mut pos = 0;
    while pos < n {
        let prefix = if out.lines.is_empty() {
            first_prefix
        } else {
            cont_prefix
        };
        let prefix_w = r.str_width(prefix);
        let avail = width.saturating_sub(prefix_w);

        // (end of this line, start of the next line)
        let mut best: Option<(usize, usize)> = None;
        let mut first_ok: Option<(usize, usize)> = None;
        let mut w = 0;
        for k in pos + 1..=n {
            w += r.char_width(content[k - 1]);
            let next = if k == n {
                Some(n)
            } else {
                break_at(r, content, k, long_word)
            };
            if let Some(ns) = next {
                if k == n || !looks_like_new_block(r, content, ns) {
                    let last = content[k - 1];
                    let fits = w <= avail
                        || (hang && r.is_hangable(last) && w - r.char_width(last) <= avail);
                    if first_ok.is_none() {
                        first_ok = Some((k, ns));
                    }
                    if fits {
                        best = Some((k, ns));
                    }
                }
            }
            if w > avail + 2 && first_ok.is_some() {
                break;
            }
        }
        // if no break fits, let the unbreakable word overflow (R3)
        let (end, next) = best.or(first_ok).unwrap_or((n, n));

        let mut line = String::from(prefix);
        line.extend(&content[pos..end]);
        out.prefix_lens.push(prefix.len());
        out.lines.push(line);
        out.ranges.push((pos, end));
        pos = next;
    }
    out
}

impl Wrapped {
    /// Converts offset `off` in `content` to (line, byte column).
    pub fn locate(&self, content: &[char], off: usize) -> (usize, usize) {
        for (i, &(s, e)) in self.ranges.iter().enumerate() {
            if off <= e || i + 1 == self.ranges.len() {
                let off = off.clamp(s, e);
                let bytes: usize = content[s..off].iter().map(|c| c.len_utf8()).sum();
                return (i, self.prefix_lens[i] + bytes);
            }
            // a position on a dropped space moves to the start of the next line
            if off < self.ranges[i + 1].0 {
                return (i + 1, self.prefix_lens[i + 1]);
            }
        }
        (0, 0)
    }
}
