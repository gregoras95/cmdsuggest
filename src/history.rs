//! Shell-history parsing and scoring.
//!
//! Supports bash (`~/.bash_history`, plain lines) and zsh
//! (`~/.zsh_history`, `: <timestamp>:<dur>;<command>` extended format).
//!
//! Each unique command line gets a score combining how often it appears
//! (frequency) and how recently (position toward the end of the file). More
//! recent entries weigh more so the tool tracks what you're doing *now*.

use std::path::Path;

use crate::read_or_empty;

pub struct HistEntry {
    pub command: String,
    pub score: f64,
}

/// Collect and score commands from whichever history files exist.
pub fn collect(home: &Path) -> Vec<HistEntry> {
    let mut lines: Vec<String> = Vec::new();

    // zsh extended history uses a leading `: ts:dur;cmd` — strip that prefix.
    let zsh = read_or_empty(&home.join(".zsh_history"));
    for raw in zsh.lines() {
        lines.push(strip_zsh_prefix(raw).to_string());
    }

    // bash history is one command per line, plain.
    let bash = read_or_empty(&home.join(".bash_history"));
    for raw in bash.lines() {
        lines.push(raw.to_string());
    }

    score(lines)
}

/// zsh extended format: `: 1700000000:0;git status`. Return the command part.
/// Plain lines (no matching prefix) are returned unchanged.
fn strip_zsh_prefix(line: &str) -> &str {
    if let Some(rest) = line.strip_prefix(": ") {
        if let Some(idx) = rest.find(';') {
            return &rest[idx + 1..];
        }
    }
    line
}

/// Turn an ordered list of history lines into scored unique entries.
/// Order matters: later lines are more recent and get a higher recency weight.
fn score(lines: Vec<String>) -> Vec<HistEntry> {
    use std::collections::HashMap;

    let total = lines.len().max(1) as f64;
    let mut acc: HashMap<String, f64> = HashMap::new();

    for (i, line) in lines.into_iter().enumerate() {
        let cmd = line.trim();
        if cmd.is_empty() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_zsh_extended_prefix() {
        assert_eq!(strip_zsh_prefix(": 1700000000:0;git status"), "git status");
    }

    #[test]
    fn leaves_plain_lines() {
        assert_eq!(strip_zsh_prefix("git status"), "git status");
    }

    #[test]
    fn frequency_and_recency() {
        // "b" appears twice and later; it must outscore single, older "a".
        let out = score(vec![
            "a".into(),
            "b".into(),
            "b".into(),
        ]);
        assert_eq!(out[0].command, "b");
    }

    #[test]
    fn skips_blank_lines() {
        let out = score(vec!["".into(), "   ".into(), "ls".into()]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].command, "ls");
    }
}
