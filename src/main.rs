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
//!   cmdsuggest --histfile P    history file (default $HISTFILE, ~/.bash_history)
//!   cmdsuggest --log P         run log (default $CMDSUGGEST_LOG,
//!                              ~/.local/share/cmdsuggest/log)
//!   cmdsuggest --ignore PATS   colon-separated globs never to suggest
//!                              (default $CMDSUGGEST_IGNORE)
//!   cmdsuggest init bash       print the bash integration, for
//!                              eval "$(cmdsuggest init bash)" in ~/.bashrc
//!   cmdsuggest setup           add that line to ~/.bashrc (--uninstall removes)
//!   cmdsuggest update          reinstall the latest release over this binary
//!   cmdsuggest --version
//!   cmdsuggest --help

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

mod context;
mod edit;
mod history;
mod ignore;
mod paths;
mod rank;
mod runlog;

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
    /// Empty means: fall back to the environment, then the default.
    histfile: String,
    log: String,
    ignore: String,
}

fn parse_args() -> Args {
    let mut prefix = String::new();
    let mut limit = 10usize;
    let mut complete = false;
    let (mut histfile, mut log, mut ignore) = (String::new(), String::new(), String::new());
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
            "--version" | "-V" => {
                println!("cmdsuggest {}", env!("CARGO_PKG_VERSION"));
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
                let v = flag_value(&mut args, &a);
                limit = v
                    .parse()
                    .unwrap_or_else(|_| usage_error(&format!("{a} needs a number, got '{v}'")));
            }
            // An empty value is fine: it means "use the default".
            "--histfile" => histfile = flag_value(&mut args, &a),
            "--log" => log = flag_value(&mut args, &a),
            "--ignore" => ignore = flag_value(&mut args, &a),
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
        histfile,
        log,
        ignore,
    }
}

/// The argument after a flag that takes a value; a missing one is an error.
fn flag_value(args: &mut impl Iterator<Item = String>, flag: &str) -> String {
    args.next()
        .unwrap_or_else(|| usage_error(&format!("{flag} needs a value")))
}

/// Report a bad command line and exit 2, the usual code for usage errors.
fn usage_error(msg: &str) -> ! {
    eprintln!("cmdsuggest: {msg} (see cmdsuggest --help)");
    process::exit(2);
}

/// The flag value, else the environment variable, else None.
fn flag_or_env(flag: &str, var: &str) -> Option<String> {
    if !flag.is_empty() {
        return Some(flag.to_string());
    }
    env::var(var).ok().filter(|v| !v.is_empty())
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
         \tcmdsuggest --histfile P    history file (default $HISTFILE, ~/.bash_history)\n\
         \tcmdsuggest --log P         run log (default $CMDSUGGEST_LOG,\n\
         \t                             ~/.local/share/cmdsuggest/log)\n\
         \tcmdsuggest --ignore PATS   colon-separated globs never to suggest\n\
         \t                             (default $CMDSUGGEST_IGNORE)\n\
         \tcmdsuggest init bash       print bash setup; in ~/.bashrc:\n\
         \t                             eval \"$(cmdsuggest init bash)\"\n\
         \t           [--picker]       also bind Ctrl-Space (accept) and Ctrl-G (fzf)\n\
         \tcmdsuggest setup [--picker] add the init line to ~/.bashrc (once)\n\
         \tcmdsuggest setup --uninstall remove it again\n\
         \tcmdsuggest update [--version vX.Y.Z] reinstall the latest release\n\
         \tcmdsuggest --version\n\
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
    if argv.first().map(String::as_str) == Some("edit") {
        process::exit(edit::run(&argv[1..]));
    }
    if argv.first().map(String::as_str) == Some("sigint") {
        process::exit(edit::sigint(&argv[1..]));
    }
    if argv.first().map(String::as_str) == Some("update") {
        run_update(&argv[1..]);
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

    let histfile = flag_or_env(&args.histfile, "HISTFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".bash_history"));
    let log_path = flag_or_env(&args.log, "CMDSUGGEST_LOG")
        .map(PathBuf::from)
        .unwrap_or_else(|| default_log(&home));
    let ignore =
        ignore::Ignore::new(&flag_or_env(&args.ignore, "CMDSUGGEST_IGNORE").unwrap_or_default());

    // 1. History-based candidates (frequency + recency weighted), with the
    // run log folded in: this directory first, never-succeeded dropped.
    let log = runlog::load(&log_path, &cwd);
    let hist = rank::apply_log(history::collect(&histfile), &log, &ignore);

    // 2. Directory-context candidates (git repo, Cargo.toml, package.json, ...).
    let ctx = context::detect(&cwd);
    let ctx_cmds: Vec<String> = context::suggestions(&ctx)
        .into_iter()
        .filter(|c| !ignore.matches(c))
        .collect();

    if args.complete {
        // Exactly one line, or nothing. The shell strips the typed prefix and
        // shows the remaining tail as dimmed ghost text. History first, then
        // context, then a file name for the last word.
        let best = rank::complete_best(&hist, &ctx_cmds, &args.prefix)
            .or_else(|| paths::complete(&args.prefix, &cwd, &home));
        if let Some(command) = best {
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

/// Where the bash integration writes the run log unless CMDSUGGEST_LOG says.
fn default_log(home: &Path) -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"))
        .join("cmdsuggest/log")
}

/// The installer attached to the latest release, so `update` never runs
/// unreleased code from the main branch.
const INSTALL_URL: &str =
    "https://github.com/gregoras95/cmdsuggest/releases/latest/download/install.sh";

/// Downloads the installer ($1) and its .sha256, checks the hash and runs the
/// installer with the remaining arguments.
const UPDATE_SH: &str = r#"u=$1; shift
get() { curl -fsSL -o "$2" "$1" 2>/dev/null || wget -qO "$2" "$1" 2>/dev/null; }
sha() { sha256sum "$1" 2>/dev/null || shasum -a 256 "$1"; }
t=$(mktemp -d) || exit 1
trap 'rm -rf "$t"' EXIT
get "$u" "$t/install.sh" && get "$u.sha256" "$t/sum" ||
  { echo "cmdsuggest: cannot download $u (need curl or wget)" >&2; exit 1; }
want=$(cut -d' ' -f1 "$t/sum")
have=$(sha "$t/install.sh" | cut -d' ' -f1)
[ -n "$want" ] && [ "$want" = "$have" ] ||
  { echo "cmdsuggest: install.sh does not match its sha256, not running it" >&2; exit 1; }
sh "$t/install.sh" "$@""#;

/// `cmdsuggest update [install.sh flags]`: rerun the installer into the
/// prefix this binary lives in (`<prefix>/bin/cmdsuggest`).
fn run_update(rest: &[String]) {
    let exe = env::current_exe()
        .ok()
        .and_then(|p| fs::canonicalize(p).ok());
    let prefix = exe
        .as_deref()
        .and_then(Path::parent)
        .filter(|d| d.file_name().is_some_and(|n| n == "bin"))
        .and_then(Path::parent);
    let mut cmd = process::Command::new("sh");
    cmd.args(["-c", UPDATE_SH, "sh", INSTALL_URL]);
    if let Some(prefix) = prefix {
        cmd.arg("--prefix").arg(prefix);
    }
    cmd.args(rest);
    match cmd.status() {
        Ok(st) => process::exit(st.code().unwrap_or(1)),
        Err(err) => {
            eprintln!("cmdsuggest: cannot run sh: {err}");
            process::exit(1);
        }
    }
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
        assert!(s.contains("_cmdsuggest_edit"));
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
