//! cmdsuggest — suggest terminal commands from shell history + directory context.
//!
//! Prints ranked command suggestions to stdout, one per line. Designed to be
//! called by a shell widget on a keybind; the widget puts the chosen line onto
//! the command line (it does NOT auto-run it).
//!
//! Usage:
//!   cmdsuggest [PREFIX]        print suggestions, optionally filtered by PREFIX
//!   cmdsuggest --limit N       cap number of suggestions (default 10)
//!   cmdsuggest --complete P    print ONE best full command starting with P
//!                              (for inline ghost text; empty P prints nothing)
//!   cmdsuggest init bash       print the bash integration, for
//!                              eval "$(cmdsuggest init bash)" in ~/.bashrc
//!   cmdsuggest setup           add that line to ~/.bashrc (--uninstall removes)
//!   cmdsuggest --help

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

mod context;
mod history;
mod rank;

use rank::Suggestion;

/// Inline ghost-text integration, printed by `cmdsuggest init bash`.
const INLINE_BASH: &str = include_str!("../shell/cmdsuggest-inline.bash");
/// Ctrl-Space / Ctrl-G widget, added by `cmdsuggest init bash --picker`.
const PICKER_BASH: &str = include_str!("../shell/cmdsuggest.bash");

struct Args {
    prefix: String,
    limit: usize,
    /// Completion mode: print exactly one full command starting with the prefix,
    /// for inline ghost text. Empty prefix prints nothing.
    complete: bool,
}

fn parse_args() -> Args {
    let mut prefix = String::new();
    let mut limit = 10usize;
    let mut complete = false;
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
            "--complete" | "-c" => {
                complete = true;
            }
            "--" => {
                // Everything after `--` is a positional prefix, even if it
                // starts with a dash. The shell widget relies on this.
                positional_only = true;
            }
            "--limit" | "-n" => {
                limit = args.next().and_then(|v| v.parse().ok()).unwrap_or(limit);
            }
            other => {
                // First non-flag positional is treated as the prefix. Extra
                // positionals are joined with a space (user may have typed a
                // multi-word prefix on the command line).
                push_prefix(&mut prefix, other);
            }
        }
    }

    Args {
        prefix,
        limit,
        complete,
    }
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
         \tcmdsuggest --complete -- P print one best full command starting with P\n\
         \tcmdsuggest init bash       print bash setup; in ~/.bashrc:\n\
         \t                             eval \"$(cmdsuggest init bash)\"\n\
         \t           [--picker]       also bind Ctrl-Space (accept) and Ctrl-G (fzf)\n\
         \tcmdsuggest setup [--picker] add the init line to ~/.bashrc (once)\n\
         \tcmdsuggest setup --uninstall remove it again\n\
         \tcmdsuggest --help\n\
         \n\
         Output is one command per line, best first. Intended to be wired to a\n\
         shell keybind that inserts the chosen line onto the command line."
    );
}

fn main() {
    let argv: Vec<String> = env::args().skip(1).collect();
    if argv.first().map(String::as_str) == Some("init") {
        run_init(&argv[1..]);
        return;
    }
    if argv.first().map(String::as_str) == Some("setup") {
        run_setup(&argv[1..]);
        return;
    }

    let args = parse_args();

    // Completion mode: an empty prefix means an empty command line — show no
    // ghost text at all.
    if args.complete && args.prefix.trim().is_empty() {
        return;
    }

    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let home = home_dir();

    // 1. History-based candidates (frequency + recency weighted).
    let hist = history::collect(&home);

    // 2. Directory-context candidates (git repo, Cargo.toml, package.json, ...).
    let ctx = context::detect(&cwd);
    let ctx_cmds = context::suggestions(&ctx);

    if args.complete {
        // Exactly one line, or nothing. The shell strips the typed prefix and
        // shows the remaining tail as dimmed ghost text. History-first ranking.
        if let Some(command) = rank::complete_best(hist, ctx_cmds, &args.prefix) {
            println!("{command}");
        }
        return;
    }

    // 3. Merge + rank into a single ordered list (list / picker mode).
    let suggestions = rank::merge(hist, ctx_cmds, &args.prefix, args.limit);

    for Suggestion { command, .. } in suggestions {
        println!("{command}");
    }
}

/// `cmdsuggest init <shell> [--picker]`: print the shell integration with this
/// binary's own path baked in, so it works without being on PATH.
fn run_init(rest: &[String]) {
    let shell = rest.first().map(String::as_str).unwrap_or("");
    if shell != "bash" {
        eprintln!("cmdsuggest: init supports only bash (got {shell:?})");
        process::exit(2);
    }
    let picker = rest[1..].iter().any(|a| a == "--picker");
    let exe = env::current_exe().ok();
    print!("{}", init_script(exe.as_deref(), picker));
}

fn init_script(exe: Option<&Path>, picker: bool) -> String {
    let mut out = String::new();
    if let Some(exe) = exe {
        out.push_str(&format!(
            "CMDSUGGEST_BIN=${{CMDSUGGEST_BIN:-{}}}\n",
            shell_quote(&exe.to_string_lossy())
        ));
    }
    out.push_str(INLINE_BASH);
    if picker {
        out.push_str(PICKER_BASH);
    }
    out
}

/// Marker on the line `setup` writes, so it can find and remove it later.
const SETUP_MARKER: &str = "# added by cmdsuggest setup";

/// `cmdsuggest setup [--picker] [--uninstall]`: add (or remove) the init line
/// in ~/.bashrc. Adding is a no-op when the line is already there.
fn run_setup(rest: &[String]) {
    let picker = rest.iter().any(|a| a == "--picker");
    let uninstall = rest.iter().any(|a| a == "--uninstall");
    let Some(home) = env::var_os("HOME").map(PathBuf::from) else {
        eprintln!("cmdsuggest: HOME is not set");
        process::exit(1);
    };
    let rc = home.join(".bashrc");
    let current = read_or_empty(&rc);

    let new = if uninstall {
        match remove_setup_line(&current) {
            Some(text) => text,
            None => {
                println!("cmdsuggest: nothing to remove in {}", rc.display());
                return;
            }
        }
    } else {
        let exe = match env::current_exe() {
            Ok(exe) => exe,
            Err(err) => {
                eprintln!("cmdsuggest: cannot find own path: {err}");
                process::exit(1);
            }
        };
        match add_setup_line(&current, &setup_line(&exe, picker)) {
            Some(text) => text,
            None => {
                println!("cmdsuggest: already set up in {}", rc.display());
                return;
            }
        }
    };

    if let Err(err) = fs::write(&rc, new) {
        eprintln!("cmdsuggest: cannot write {}: {err}", rc.display());
        process::exit(1);
    }
    if uninstall {
        println!("cmdsuggest: removed from {}", rc.display());
    } else {
        println!(
            "cmdsuggest: added to {}; open a new terminal to use it",
            rc.display()
        );
    }
}

fn setup_line(exe: &Path, picker: bool) -> String {
    let flag = if picker { " --picker" } else { "" };
    format!(
        "eval \"$({} init bash{flag})\" {SETUP_MARKER}",
        shell_quote(&exe.to_string_lossy())
    )
}

/// The rc text with `line` appended, or None if cmdsuggest is already set up.
fn add_setup_line(rc: &str, line: &str) -> Option<String> {
    let already = |l: &str| {
        let l = l.trim_start();
        !l.starts_with('#') && l.contains("cmdsuggest") && l.contains(" init bash")
    };
    if rc.lines().any(already) {
        return None;
    }
    let mut out = rc.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(line);
    out.push('\n');
    Some(out)
}

/// The rc text without lines `setup` wrote, or None if there were none.
fn remove_setup_line(rc: &str) -> Option<String> {
    if !rc.lines().any(|l| l.contains(SETUP_MARKER)) {
        return None;
    }
    let mut out: String = rc
        .lines()
        .filter(|l| !l.contains(SETUP_MARKER))
        .map(|l| format!("{l}\n"))
        .collect();
    if !rc.ends_with('\n') && out.ends_with('\n') {
        out.pop();
    }
    Some(out)
}

/// Single-quote for bash: 'it'\''s' style.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(shell_quote("/a b/it's"), "'/a b/it'\\''s'");
    }

    #[test]
    fn init_script_bakes_in_binary_path() {
        let s = init_script(Some(Path::new("/opt/x y/cmdsuggest")), false);
        assert!(s.starts_with("CMDSUGGEST_BIN=${CMDSUGGEST_BIN:-'/opt/x y/cmdsuggest'}\n"));
        assert!(s.contains("_cmdsuggest_paint"));
        assert!(!s.contains("_cmdsuggest_widget_pick"));
    }

    #[test]
    fn setup_adds_line_once() {
        let line = setup_line(Path::new("/x/cmdsuggest"), false);
        assert_eq!(
            line,
            "eval \"$('/x/cmdsuggest' init bash)\" # added by cmdsuggest setup"
        );
        let rc = add_setup_line("alias ll='ls -l'", &line).unwrap();
        assert_eq!(rc, format!("alias ll='ls -l'\n{line}\n"));
        assert!(add_setup_line(&rc, &line).is_none());
        // A hand-written init line also counts as set up.
        assert!(add_setup_line("eval \"$(cmdsuggest init bash)\"\n", &line).is_none());
    }

    #[test]
    fn setup_uninstall_removes_only_its_line() {
        let line = setup_line(Path::new("/x/cmdsuggest"), true);
        let rc = format!("a\n{line}\nb\n");
        assert_eq!(remove_setup_line(&rc).unwrap(), "a\nb\n");
        assert!(remove_setup_line("a\nb\n").is_none());
    }

    #[test]
    fn init_script_picker_adds_widget() {
        let s = init_script(None, true);
        assert!(s.starts_with("# cmdsuggest"));
        assert!(s.contains("_cmdsuggest_widget_pick"));
    }
}
