//! Merge history-scored commands with context commands into one ranked list.
//!
//! History scores are raw counts weighted by recency; context commands get a
//! flat boost so relevant project commands surface even with no history yet.
//! When a command appears in both, the scores add — history that agrees with
//! context ranks highest, which is exactly what we want.

use std::collections::HashMap;

use crate::history::HistEntry;

pub struct Suggestion {
    pub command: String,
    pub score: f64,
}

/// Flat score given to each context suggestion. Tuned so a context command with
/// no history sits above rarely-used history noise but below frequently-used
/// history commands. Context lists are pre-ordered, so earlier entries in a
/// list get a small ordinal bump on top of this.
const CTX_BASE: f64 = 8.0;

pub fn merge(
    hist: Vec<HistEntry>,
    ctx_cmds: Vec<String>,
    prefix: &str,
    limit: usize,
) -> Vec<Suggestion> {
    let mut scores: HashMap<String, f64> = HashMap::new();

    for HistEntry { command, score } in hist {
        *scores.entry(command).or_insert(0.0) += score;
    }

    // Context commands: earlier in the list = slightly higher (ordinal bump).
    let n = ctx_cmds.len() as f64;
    for (i, command) in ctx_cmds.into_iter().enumerate() {
        let ordinal = (n - i as f64) / n.max(1.0); // (0,1]
        *scores.entry(command).or_insert(0.0) += CTX_BASE + ordinal;
    }

    let prefix = prefix.trim();
    let mut out: Vec<Suggestion> = scores
        .into_iter()
        .filter(|(cmd, _)| prefix.is_empty() || cmd.starts_with(prefix))
        .map(|(command, score)| Suggestion { command, score })
        .collect();

    // Primary sort by score desc; tie-break alphabetically for stable output.
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap()
            .then_with(|| a.command.cmp(&b.command))
    });
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(cmd: &str, score: f64) -> HistEntry {
        HistEntry {
            command: cmd.to_string(),
            score,
        }
    }

    #[test]
    fn prefix_filters() {
        let out = merge(
            vec![h("git status", 5.0), h("cargo build", 5.0)],
            vec![],
            "git",
            10,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].command, "git status");
    }

    #[test]
    fn history_and_context_scores_add() {
        // "cargo build" is both frequent history and a context command; it
        // should outrank a context-only command.
        let out = merge(
            vec![h("cargo build", 20.0)],
            vec!["cargo build".into(), "cargo test".into()],
            "",
            10,
        );
        assert_eq!(out[0].command, "cargo build");
    }

    #[test]
    fn context_beats_rare_history() {
        let out = merge(
            vec![h("some-rare-cmd", 1.0)],
            vec!["cargo build".into()],
            "",
            10,
        );
        assert_eq!(out[0].command, "cargo build");
    }

    #[test]
    fn limit_truncates() {
        let out = merge(
            vec![h("a", 1.0), h("b", 2.0), h("c", 3.0)],
            vec![],
            "",
            2,
        );
        assert_eq!(out.len(), 2);
    }
}
