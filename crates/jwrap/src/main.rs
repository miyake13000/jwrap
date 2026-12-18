//! The jwrap command: wraps plain text containing Japanese by display width, with kinsoku rules.
//!
//! This command is for people at a terminal. Editors call jwrap-nvim and the like instead.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use jwrap::edit::{ColumnUnit, from_byte_col, to_byte_col};
use jwrap::{Config, Hang, Rules, align_right, format_range, lint};

/// Wrap Japanese plain text by display width, with kinsoku (line-breaking) rules.
#[derive(Parser)]
#[command(name = "jwrap", version)]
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
        /// Format only lines A to B (1-based, inclusive)
        #[arg(long, value_name = "A:B", value_parser = parse_range)]
        range: Option<(usize, usize)>,
        /// Input file; reads standard input if omitted or "-"
        file: Option<PathBuf>,
    },
    /// Report over-width lines and kinsoku violations (exits with 1 if any)
    Lint {
        /// Input file; reads standard input if omitted or "-"
        file: Option<PathBuf>,
    },
    /// Right-align the text from column C of line N to the end of the line
    Align {
        /// Line number (1-based)
        #[arg(long, value_name = "N")]
        line: usize,
        /// Start column of the text to align (1-based, in characters, as shown by lint)
        #[arg(long, value_name = "C")]
        col: usize,
        /// Input file; reads standard input if omitted or "-"
        file: Option<PathBuf>,
    },
}

fn parse_range(s: &str) -> Result<(usize, usize), String> {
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

fn read_input(file: Option<&Path>) -> Result<String, String> {
    match file {
        Some(path) if path != Path::new("-") => std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display())),
        _ => {
            let mut s = String::new();
            io::stdin()
                .read_to_string(&mut s)
                .map_err(|e| format!("cannot read standard input (is it UTF-8?): {e}"))?;
            Ok(s)
        }
    }
}

fn write_lines(out: &mut impl Write, lines: &[String], trailing: bool) -> Result<(), String> {
    let mut s = lines.join("\n");
    if trailing && !lines.is_empty() {
        s.push('\n');
    }
    out.write_all(s.as_bytes()).map_err(|e| e.to_string())
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    let rules = load_rules(&cli.rules)?;
    let file = match &cli.command {
        Command::Format { file, .. } | Command::Lint { file } | Command::Align { file, .. } => {
            file.as_deref()
        }
    };
    let input = read_input(file)?;
    let trailing = input.ends_with('\n');
    let lines: Vec<String> = input.lines().map(str::to_string).collect();
    let n = lines.len();

    let out = io::stdout();
    let mut out = out.lock();

    match &cli.command {
        Command::Format { range, .. } => {
            let (s, e) = match *range {
                Some((s, e)) => (s.saturating_sub(1), e),
                None => (0, n),
            };
            let o = format_range(&lines, s, e, None, &rules);
            write_lines(&mut out, &o.lines, trailing)?;
        }
        Command::Align { line, col, .. } => {
            if *line == 0 || *line > n {
                return Err(format!("--line must be between 1 and {n}: {line}"));
            }
            let text = &lines[line - 1];
            let c = to_byte_col(text, col.saturating_sub(1), ColumnUnit::Char);
            let o = align_right(&lines, line - 1, c, None, &rules);
            write_lines(&mut out, &o.lines, trailing)?;
        }
        Command::Lint { file } => {
            let name = file.as_deref().filter(|f| *f != Path::new("-"));
            let diags = lint(&lines, &rules);
            for d in &diags {
                let col = from_byte_col(&lines[d.line], d.col, ColumnUnit::Char) + 1;
                let at = match name {
                    Some(f) => format!("{}:{}:{col}", f.display(), d.line + 1),
                    None => format!("{}:{col}", d.line + 1),
                };
                writeln!(out, "{at}: [{}] {}", d.code.as_str(), d.message)
                    .map_err(|e| e.to_string())?;
            }
            if !diags.is_empty() {
                return Ok(ExitCode::from(1));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("jwrap: error: {e}");
            ExitCode::from(2)
        }
    }
}
