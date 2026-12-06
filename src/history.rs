//! Bash-history parsing and scoring.
//!
//! Reads the bash history file (`$HISTFILE`, default `~/.bash_history`; one
//! command per line) and scores each unique
//! command by how often it appears (frequency) and how recently (position
//! toward the end of the file). More recent entries weigh more so the tool
//! tracks what you're doing *now*.

use std::path::Path;

use crate::read_or_empty;

pub struct HistEntry {
    pub command: String,
    pub score: f64,
}

/// Collect and score commands from the history file at `path`.
pub fn collect(path: &Path) -> Vec<HistEntry> {
    let bash = read_or_empty(path);
    let lines: Vec<String> = bash.lines().map(|s| s.to_string()).collect();
    score(lines)
}

/// Turn an ordered list of history lines into scored unique entries.
/// Order matters: later lines are more recent and get a higher recency weight.
fn score(lines: Vec<String>) -> Vec<HistEntry> {
    use std::collections::HashMap;

    let total = lines.len().max(1) as f64;
    let mut acc: HashMap<String, f64> = HashMap::new();

    for (i, line) in lines.into_iter().enumerate() {
        let cmd = line.trim();
        if cmd.is_empty() || is_timestamp(cmd) {
            continue;
        }
        // Recency in [0,1]: oldest ~0, newest ~1.
        let recency = i as f64 / total;
        // Each occurrence adds a base of 1 (frequency) plus a recency bonus.
        // The bonus is quadratic so very recent commands stand out sharply.
        let weight = 1.0 + 2.0 * recency * recency;
        *acc.entry(cmd.to_string()).or_insert(0.0) += weight;
    }

    let mut out: Vec<HistEntry> = acc
        .into_iter()
        .map(|(command, score)| HistEntry { command, score })
        .collect();
    out.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
    out
}

/// `HISTTIMEFORMAT` makes bash write a `#<epoch>` line before each command.
/// Those are metadata, not commands.
fn is_timestamp(line: &str) -> bool {
    line.len() > 1 && line.starts_with('#') && line[1..].bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequency_and_recency() {
        // "b" appears twice and later; it must outscore single, older "a".
        let out = score(vec!["a".into(), "b".into(), "b".into()]);
        assert_eq!(out[0].command, "b");
    }

    #[test]
    fn skips_blank_lines() {
        let out = score(vec!["".into(), "   ".into(), "ls".into()]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].command, "ls");
    }

    #[test]
    fn skips_histtimeformat_timestamps() {
        let out = score(vec!["#1733400000".into(), "ls".into(), "# comment".into()]);
        let cmds: Vec<&str> = out.iter().map(|e| e.command.as_str()).collect();
        assert!(!cmds.contains(&"#1733400000"));
        assert!(cmds.contains(&"ls"));
        assert!(cmds.contains(&"# comment"));
    }
}
