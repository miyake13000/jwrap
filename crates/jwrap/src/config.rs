//! Configuration (docs/requirements.md §4) and the rules built from it.

use std::collections::HashSet;

use regex::Regex;
use unicode_width::UnicodeWidthChar;

/// Hanging punctuation at the end of a line (R2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum Hang {
    /// Punctuation may hang into columns W+1 and W+2.
    Over,
    /// No hanging: punctuation is pushed to the next line with the preceding character.
    Off,
}

/// User settings. Can be read from a JSON file; omitted fields take their default values.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default, deny_unknown_fields))]
pub struct Config {
    /// Maximum line width W.
    pub width: usize,
    pub hang: Hang,
    /// Width of East Asian ambiguous characters (1 or 2).
    pub ambiwidth: usize,
    /// Tab width in indentation.
    pub tabstop: usize,
    /// Regular expressions for list markers, anchored at the start of the line body.
    /// If capture group 1 exists, the marker ends where that group ends.
    pub markers: Vec<String>,
    pub line_start_forbidden: String,
    pub line_end_forbidden: String,
    pub hangable: String,
    pub inseparable: String,
}

pub const DEFAULT_MARKERS: &[&str] = &[
    r"\([0-9]+\)",
    r"\([A-Za-z]\)",
    r"\((?:ii|iii|iv|vi|vii|viii|ix)\)",
    r"（[0-9０-９]+）",
    r"（[A-Za-zＡ-Ｚａ-ｚ]）",
    r"([0-9]+[.)])(?:[^0-9]|$)",
    r"[0-9０-９]+．",
    r"[①-⑳]",
    r"<[^<>\s]+>",
    r"【[^】]+】",
    r"No\.[0-9A-Za-z]+-[0-9]+",
    r"[・●○■□◆◇▼▽※]",
    r"([-*+•])(?:[ \t]|$)",
];

pub const DEFAULT_LINE_START_FORBIDDEN: &str = concat!(
    "、。，．",
    "）］｝〕〉》」』】〙〗〟’”｠»",
    "ゝゞヽヾ々〻ー",
    "ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ",
    "‐゠–〜～：；？！％",
    ")]},.:;!?%",
);
pub const DEFAULT_LINE_END_FORBIDDEN: &str = "（［｛〔〈《「『【〘〖〝‘“｟«([{";
pub const DEFAULT_HANGABLE: &str = "、。，．";
pub const DEFAULT_INSEPARABLE: &str = "…‥―";

impl Default for Config {
    fn default() -> Self {
        Self {
            width: 70,
            hang: Hang::Over,
            ambiwidth: 2,
            tabstop: 8,
            markers: DEFAULT_MARKERS.iter().map(|s| s.to_string()).collect(),
            line_start_forbidden: DEFAULT_LINE_START_FORBIDDEN.to_string(),
            line_end_forbidden: DEFAULT_LINE_END_FORBIDDEN.to_string(),
            hangable: DEFAULT_HANGABLE.to_string(),
            inseparable: DEFAULT_INSEPARABLE.to_string(),
        }
    }
}

/// Whitespace used for indentation and separation.
pub fn is_ws(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\u{3000}'
}

/// Settings compiled into a form that is quick to query.
#[derive(Debug, Clone)]
pub struct Rules {
    pub cfg: Config,
    markers: Vec<Regex>,
    quote_re: Regex,
    start_forbidden: HashSet<char>,
    end_forbidden: HashSet<char>,
    hangable: HashSet<char>,
    inseparable: HashSet<char>,
}

impl Rules {
    pub fn new(cfg: Config) -> Result<Self, String> {
        if cfg.width == 0 {
            return Err("width must be at least 1".into());
        }
        if cfg.ambiwidth != 1 && cfg.ambiwidth != 2 {
            return Err("ambiwidth must be 1 or 2".into());
        }
        let markers = cfg
            .markers
            .iter()
            .map(|p| {
                Regex::new(&format!("^(?:{p})"))
                    .map_err(|e| format!("invalid marker pattern {p:?}: {e}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            markers,
            quote_re: Regex::new(r"^(?:[ \t]*>)+ ?").unwrap(),
            start_forbidden: cfg.line_start_forbidden.chars().collect(),
            end_forbidden: cfg.line_end_forbidden.chars().collect(),
            hangable: cfg.hangable.chars().collect(),
            inseparable: cfg.inseparable.chars().collect(),
            cfg,
        })
    }

    pub fn width(&self) -> usize {
        self.cfg.width
    }

    pub fn hang(&self) -> bool {
        self.cfg.hang == Hang::Over
    }

    /// Display width of one character. A tab counts as 1; callers expand tabs in indentation.
    pub fn char_width(&self, c: char) -> usize {
        if c == '\t' {
            return 1;
        }
        let w = if self.cfg.ambiwidth >= 2 {
            c.width_cjk()
        } else {
            c.width()
        };
        w.unwrap_or(0)
    }

    /// Display width of a string. Tabs are expanded to tabstop, counting from column `start_col`.
    pub fn str_width_from(&self, s: &str, start_col: usize) -> usize {
        let ts = self.cfg.tabstop.max(1);
        let mut col = start_col;
        for c in s.chars() {
            if c == '\t' {
                col = (col / ts + 1) * ts;
            } else {
                col += self.char_width(c);
            }
        }
        col - start_col
    }

    pub fn str_width(&self, s: &str) -> usize {
        self.str_width_from(s, 0)
    }

    /// Whether `c` is a narrow character that forms words (letters, digits, ...). Runs of them are not split (R3).
    /// Ambiguous characters count as wide here, so that the result does not depend on `ambiwidth`.
    pub fn is_narrow(&self, c: char) -> bool {
        if c == ' ' || c.is_control() {
            return false;
        }
        if ('\u{FF61}'..='\u{FF9F}').contains(&c) {
            return false; // halfwidth katakana is treated as Japanese text
        }
        c.width_cjk() == Some(1)
    }

    pub fn is_start_forbidden(&self, c: char) -> bool {
        self.start_forbidden.contains(&c)
    }

    pub fn is_end_forbidden(&self, c: char) -> bool {
        self.end_forbidden.contains(&c)
    }

    pub fn is_hangable(&self, c: char) -> bool {
        self.hangable.contains(&c)
    }

    pub fn is_inseparable(&self, c: char) -> bool {
        self.inseparable.contains(&c)
    }

    /// Length in bytes of the quote prefix (`> ` and so on).
    pub fn quote_len(&self, line: &str) -> usize {
        self.quote_re.find(line).map_or(0, |m| m.end())
    }

    /// Length in bytes of the list marker at the start of `s`, or None if there is none.
    pub fn marker_len(&self, s: &str) -> Option<usize> {
        for re in &self.markers {
            if let Some(caps) = re.captures(s) {
                let end = caps
                    .get(1)
                    .map_or_else(|| caps.get(0).unwrap().end(), |g| g.end());
                if end > 0 {
                    return Some(end);
                }
            }
        }
        None
    }
}
