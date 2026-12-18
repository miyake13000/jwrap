//! jwrap-nvim: the jwrap backend called by the Neovim plugin.
//!
//! Reads the buffer from standard input and writes the result to standard output as JSON.
//! Positions follow the Neovim API (1-based lines, 0-based byte columns).
//! The command for people is `jwrap`, in the jwrap crate.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use jwrap::edit::{ambiguous_ranges, auto_wrap, diff, newline};
use jwrap::{Config, Cursor, Hang, Outcome, Rules, align_right, format_range, lint, reflow_from};
use serde_json::json;

/// Backend of the jwrap Neovim plugin: reads the buffer from stdin and writes JSON to stdout.
///
/// Lines are 1-based and columns are 0-based byte offsets, as in nvim_win_get_cursor().
#[derive(Parser)]
#[command(name = "jwrap-nvim", version)]
struct Cli {
    #[command(flatten)]
    rules: RuleArgs,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
#[command(next_help_heading = "Formatting options")]
struct RuleArgs {
    /// Maximum line width in columns [default: 70]
    #[arg(long, global = true, value_name = "N")]
    width: Option<usize>,
    /// Whether punctuation (、。，．) may hang past the width [default: over]
    #[arg(long, global = true, value_name = "MODE")]
    hang: Option<HangArg>,
    /// Width of East Asian ambiguous characters [default: 2]
    #[arg(long, global = true, value_name = "1|2", value_parser = clap::value_parser!(u8).range(1..=2))]
    ambiwidth: Option<u8>,
    /// Config file (JSON); command-line options take precedence
    #[arg(long, global = true, value_name = "FILE")]
    config: Option<PathBuf>,
}

#[derive(Clone, Copy, ValueEnum)]
enum HangArg {
    Over,
    Off,
}

#[derive(Subcommand)]
enum Command {
    /// Format all paragraphs
    Format {
        /// Format only lines A to B (inclusive)
        #[arg(long, value_name = "A:B", value_parser = parse_pair)]
        range: Option<(usize, usize)>,
        /// Cursor position to track
        #[arg(long, value_name = "L:C", value_parser = parse_pair)]
        cursor: Option<(usize, usize)>,
    },
    /// Reflow from line N to the end of its paragraph
    Reflow {
        /// Line number
        #[arg(long, value_name = "N")]
        line: usize,
        /// Cursor column on line N, used when --cursor is not given
        #[arg(long, value_name = "C")]
        col: Option<usize>,
        /// Cursor position to track
        #[arg(long, value_name = "L:C", value_parser = parse_pair)]
        cursor: Option<(usize, usize)>,
    },
    /// Break the line at N:C and reflow the rest of the paragraph
    Newline {
        /// Line number
        #[arg(long, value_name = "N")]
        line: usize,
        /// Column (byte offset)
        #[arg(long, value_name = "C")]
        col: usize,
    },
    /// Follow an edit on line N (reflow only when needed)
    Wrap {
        /// Line number of the edit
        #[arg(long, value_name = "N")]
        line: usize,
        /// Cursor column (byte offset)
        #[arg(long, value_name = "C", default_value_t = 0)]
        col: usize,
        /// Content of line N before the edit
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        before: Option<String>,
    },
    /// Right-align the text from N:C to the end of the line (or to --end-col)
    Align {
        /// Line number
        #[arg(long, value_name = "N")]
        line: usize,
        /// Start of the text to align (byte offset)
        #[arg(long, value_name = "C")]
        col: usize,
        /// End of the text to align (byte offset, exclusive)
        #[arg(long, value_name = "C")]
        end_col: Option<usize>,
    },
    /// Report over-width lines and kinsoku violations (exits with 1 if any)
    Lint,
    /// Print the ranges of East Asian ambiguous characters (reads no input)
    Cellwidths,
}

fn parse_pair(s: &str) -> Result<(usize, usize), String> {
    let (a, b) = s.split_once(':').ok_or("expected A:B")?;
    let num = |v: &str| {
        v.parse::<usize>()
            .map_err(|_| format!("not a number: {v:?}"))
    };
    Ok((num(a)?, num(b)?))
}

fn load_rules(a: &RuleArgs) -> Result<Rules, String> {
    let mut cfg = match &a.config {
        Some(path) => {
            let p = path.display();
            let s = std::fs::read_to_string(path)
                .map_err(|e| format!("cannot read config file {p}: {e}"))?;
            serde_json::from_str::<Config>(&s)
                .map_err(|e| format!("invalid config file {p}: {e}"))?
        }
        None => Config::default(),
    };
    if let Some(w) = a.width {
        cfg.width = w;
    }
    if let Some(h) = a.hang {
        cfg.hang = match h {
            HangArg::Over => Hang::Over,
            HangArg::Off => Hang::Off,
        };
    }
    if let Some(w) = a.ambiwidth {
        cfg.ambiwidth = usize::from(w);
    }
    Rules::new(cfg)
}

/// Converts a 1-based line number to a 0-based index.
fn line_index(line: usize, n_lines: usize) -> Result<usize, String> {
    if line == 0 || line > n_lines {
        return Err(format!("--line must be between 1 and {n_lines}: {line}"));
    }
    Ok(line - 1)
}

fn to_cursor((l, c): (usize, usize)) -> Cursor {
    Cursor {
        line: l.saturating_sub(1),
        col: c,
    }
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    let rules = load_rules(&cli.rules)?;
    let out = io::stdout();
    let mut out = out.lock();
    let mut emit = |v: serde_json::Value| writeln!(out, "{v}").map_err(|e| e.to_string());

    if let Command::Cellwidths = cli.command {
        let v: Vec<_> = ambiguous_ranges()
            .into_iter()
            .map(|(lo, hi)| json!([lo, hi]))
            .collect();
        emit(json!({ "ranges": v }))?;
        return Ok(ExitCode::SUCCESS);
    }

    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| format!("cannot read standard input (is it UTF-8?): {e}"))?;
    // Neovim sends a newline after every line, so the final newline does not start a new line
    let lines: Vec<String> = input.lines().map(str::to_string).collect();
    let n = lines.len();

    let outcome: Outcome = match cli.command {
        Command::Cellwidths => unreachable!(),
        Command::Lint => {
            let diags = lint(&lines, &rules);
            let v: Vec<_> = diags
                .iter()
                .map(|d| {
                    json!({
                        "line": d.line, "col": d.col, "end_col": d.end_col,
                        "code": d.code.as_str(), "message": d.message,
                    })
                })
                .collect();
            emit(json!({ "diagnostics": v }))?;
            return Ok(if diags.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            });
        }
        Command::Format { range, cursor } => {
            let (s, e) = match range {
                Some((s, e)) => (s.saturating_sub(1), e),
                None => (0, n),
            };
            format_range(&lines, s, e, cursor.map(to_cursor), &rules)
        }
        Command::Reflow { line, col, cursor } => {
            let l = line_index(line, n)?;
            let cur = cursor.map(to_cursor).unwrap_or(Cursor {
                line: l,
                col: col.unwrap_or(0),
            });
            reflow_from(&lines, l, Some(cur), &rules)
        }
        Command::Newline { line, col } => {
            let l = line_index(line, n)?;
            newline(&lines, Cursor { line: l, col }, &rules)
        }
        Command::Wrap { line, col, before } => {
            let l = line_index(line, n)?;
            auto_wrap(&lines, Cursor { line: l, col }, before.as_deref(), &rules)
        }
        Command::Align { line, col, end_col } => {
            let l = line_index(line, n)?;
            align_right(&lines, l, col, end_col, &rules)
        }
    };

    let cursor = outcome.cursor.map(|c| json!([c.line + 1, c.col]));
    emit(match diff(&lines, &outcome.lines) {
        Some(e) => json!({
            "changed": true, "start": e.start, "end": e.end, "lines": e.lines, "cursor": cursor,
        }),
        None => json!({ "changed": false, "cursor": cursor }),
    })?;
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("jwrap-nvim: error: {e}");
            ExitCode::from(2)
        }
    }
}
