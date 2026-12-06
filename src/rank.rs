//! Merge history-scored commands with context commands into one ranked list.
//!
//! History scores are raw counts weighted by recency; context commands get a
//! flat boost so relevant project commands surface even with no history yet.
//! When a command appears in both, the scores add — history that agrees with
//! context ranks highest, which is exactly what we want.

use std::collections::HashMap;

use crate::history::HistEntry;
use crate::ignore::Ignore;
use crate::runlog::RunLog;

pub struct Suggestion {
    pub command: String,
    pub score: f64,
}

/// Flat score given to each context suggestion. Tuned so a context command with
/// no history sits above rarely-used history noise but below frequently-used
/// history commands. Context lists are pre-ordered, so earlier entries in a
/// list get a small ordinal bump on top of this.
const CTX_BASE: f64 = 8.0;

/// Puts every command run in the current directory above every command that
/// was not: global scores stay far below it. Run-log scores fade toward 0, so
/// the tier is `HERE_TIER * (1 + here)`, never below HERE_TIER.
const HERE_TIER: f64 = 1e6;

/// Fold the run log into history: commands run in this directory move to the
/// top tier, commands that never succeeded and ignored commands are dropped.
pub fn apply_log(hist: Vec<HistEntry>, log: &RunLog, ignore: &Ignore) -> Vec<HistEntry> {
    let mut scores: HashMap<String, f64> = HashMap::new();
    for HistEntry { command, score } in hist {
        *scores.entry(command).or_insert(0.0) += score;
    }
    for (command, here) in &log.here {
        *scores.entry(command.clone()).or_insert(0.0) += HERE_TIER * (1.0 + here);
    }
    scores
        .into_iter()
        .filter(|(c, _)| !log.failed.contains(c) && !ignore.matches(c))
        .map(|(command, score)| HistEntry { command, score })
        .collect()
}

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

    // Only strip leading whitespace: a trailing space is meaningful ("git "
    // must not match "gitk").
    let prefix = prefix.trim_start();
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

/// Pick the single best full command that starts with `prefix`, for inline
/// ghost text. History wins over context here: an inline suggestion should echo
/// what you actually typed before, so we only fall back to a context command
/// when no history entry matches the prefix. Returns None if nothing matches or
/// the only match equals the prefix (no tail to ghost).
pub fn complete_best(hist: Vec<HistEntry>, ctx_cmds: Vec<String>, prefix: &str) -> Option<String> {
    // Only strip leading whitespace: the shell compares the result against the
    // raw line, so "git " must not complete to "gitk".
    let prefix = prefix.trim_start();
    if prefix.trim_end().is_empty() {
        return None;
    }

    // History first: highest-scored entry (already sorted desc by collect, but
    // don't rely on it) that starts with the prefix and is longer than it.
    let hist_best = hist
        .into_iter()
        .filter(|e| e.command.starts_with(prefix) && e.command != prefix)
        .max_by(|a, b| a.score.partial_cmp(&b.score).unwrap());
    if let Some(e) = hist_best {
        return Some(e.command);
    }

    // Context fallback: first context command matching the prefix (lists are
    // pre-ordered best-first).
    ctx_cmds
        .into_iter()
        .find(|c| c.starts_with(prefix) && c != prefix)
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
    fn complete_prefers_history_over_context() {
        let got = complete_best(
            vec![h("git commit -m wip", 5.0)],
            vec!["git status".into()],
            "git ",
        );
        assert_eq!(got.as_deref(), Some("git commit -m wip"));
    }

    #[test]
    fn complete_falls_back_to_context() {
        let got = complete_best(vec![], vec!["cargo build".into()], "cargo b");
        assert_eq!(got.as_deref(), Some("cargo build"));
    }

    #[test]
    fn complete_empty_prefix_none() {
        let got = complete_best(vec![h("ls", 1.0)], vec![], "");
        assert_eq!(got, None);
    }

    #[test]
    fn complete_no_tail_none() {
        // Only match equals the prefix exactly — nothing to ghost.
        let got = complete_best(vec![h("ls", 1.0)], vec![], "ls");
        assert_eq!(got, None);
    }

    #[test]
    fn complete_picks_highest_scored_history() {
        let got = complete_best(
            vec![h("git push", 2.0), h("git pull", 9.0)],
            vec![],
            "git p",
        );
        assert_eq!(got.as_deref(), Some("git pull"));
    }

    #[test]
    fn complete_keeps_trailing_space() {
        let got = complete_best(vec![h("gitk", 9.0), h("git status", 2.0)], vec![], "git ");
        assert_eq!(got.as_deref(), Some("git status"));
    }

    #[test]
    fn merge_keeps_trailing_space() {
        let out = merge(
            vec![h("gitk", 9.0), h("git status", 2.0)],
            vec![],
            "git ",
            10,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].command, "git status");
    }

    #[test]
    fn log_ranks_here_first_and_drops_failed() {
        let mut log = RunLog::default();
        // Faded to the forget threshold, still above a huge global count.
        log.here.insert("cargo test".into(), 0.05);
        log.failed.insert("gti status".into());
        let hist = apply_log(
            vec![
                h("cd ..", 900_000.0),
                h("gti status", 50.0),
                h("cat secret TOKEN=x", 5.0),
            ],
            &log,
            &Ignore::new("*TOKEN=*"),
        );
        let cmds: Vec<&str> = hist.iter().map(|e| e.command.as_str()).collect();
        assert!(!cmds.contains(&"gti status"));
        assert!(!cmds.contains(&"cat secret TOKEN=x"));
        assert_eq!(
            complete_best(hist, vec![], "c").as_deref(),
            Some("cargo test")
        );
    }

    #[test]
    fn limit_truncates() {
        let out = merge(vec![h("a", 1.0), h("b", 2.0), h("c", 3.0)], vec![], "", 2);
        assert_eq!(out.len(), 2);
    }
}
