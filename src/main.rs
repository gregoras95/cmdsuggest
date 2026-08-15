//! cmdsuggest — suggest terminal commands from shell history + directory context.
//!
//! Prints ranked command suggestions to stdout, one per line. Designed to be
//! called by a shell widget on a keybind; the widget puts the chosen line onto
//! the command line (it does NOT auto-run it).
//!
//! Usage:
//!   cmdsuggest [PREFIX]        print suggestions, optionally filtered by PREFIX
//!   cmdsuggest --limit N       cap number of suggestions (default 10)
//!   cmdsuggest --help

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

mod context;
mod history;
mod rank;

use rank::Suggestion;

struct Args {
    prefix: String,
    limit: usize,
}

fn parse_args() -> Args {
    let mut prefix = String::new();
    let mut limit = 10usize;
    let mut args = env::args().skip(1);
    let mut positional_only = false;

    while let Some(a) = args.next() {
        if positional_only {
            push_prefix(&mut prefix, &a);
            continue;
        }
        match a.as_str() {
            "--help" | "-h" => {
                print_help();
                process::exit(0);
            }
            "--" => {
                // Everything after `--` is a positional prefix, even if it
                // starts with a dash. The shell widget relies on this.
                positional_only = true;
            }
            "--limit" | "-n" => {
                limit = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(limit);
            }
            other => {
                // First non-flag positional is treated as the prefix. Extra
                // positionals are joined with a space (user may have typed a
                // multi-word prefix on the command line).
                push_prefix(&mut prefix, other);
            }
        }
    }

    Args { prefix, limit }
}

/// Append a positional token to the prefix, space-separated.
fn push_prefix(prefix: &mut String, token: &str) {
    if prefix.is_empty() {
        prefix.push_str(token);
    } else {
        prefix.push(' ');
        prefix.push_str(token);
    }
}

fn print_help() {
    println!(
        "cmdsuggest — suggest terminal commands from history + directory context\n\
         \n\
         USAGE:\n\
         \tcmdsuggest [PREFIX]        print suggestions (optionally filtered by PREFIX)\n\
         \tcmdsuggest --limit N       cap number of suggestions (default 10)\n\
         \tcmdsuggest --help\n\
         \n\
         Output is one command per line, best first. Intended to be wired to a\n\
         shell keybind that inserts the chosen line onto the command line."
    );
}

fn main() {
    let args = parse_args();

    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let home = home_dir();

    // 1. History-based candidates (frequency + recency weighted).
    let hist = history::collect(&home);

    // 2. Directory-context candidates (git repo, Cargo.toml, package.json, ...).
    let ctx = context::detect(&cwd);
    let ctx_cmds = context::suggestions(&ctx);

    // 3. Merge + rank into a single ordered list.
    let suggestions = rank::merge(hist, ctx_cmds, &args.prefix, args.limit);

    for Suggestion { command, .. } in suggestions {
        println!("{command}");
    }
}

/// Best-effort home directory. Falls back to `.` so the tool never panics in a
/// weird environment (e.g. run from a cron job with no HOME).
fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Read a file to a string, returning empty on any error (missing file, perms).
/// Shared by the history module for lenient reads.
pub(crate) fn read_or_empty(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}
