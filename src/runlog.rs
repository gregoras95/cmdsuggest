//! The run log: one line per command the shell ran, written by the bash
//! integration's prompt hook as `epoch<TAB>status<TAB>cwd<TAB>command`.
//!
//! It adds what plain history lacks: where each command ran and whether it
//! worked. Commands run in the current directory rank first, fading over weeks
//! unless run again, and commands that never succeeded (typos, "command not
//! found") are dropped.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Only the newest part of the log is read, so a large log stays fast.
const READ_TAIL: u64 = 1 << 20;

/// A run counts half as much every two weeks.
const HALF_LIFE_SECS: f64 = 14.0 * 86400.0;

/// Below this a command no longer counts as run here: one run fades out after
/// about two months, ten runs after about three and a half.
const FORGET_BELOW: f64 = 0.05;

#[derive(Default)]
pub struct RunLog {
    /// Score of each command run in the current directory: each run adds up to
    /// 1, halving every HALF_LIFE_SECS since it ran.
    pub here: HashMap<String, f64>,
    /// Commands that failed every time they were logged.
    pub failed: HashSet<String>,
}

pub fn load(path: &Path, cwd: &Path) -> RunLog {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    parse(&read_tail(path), &cwd.to_string_lossy(), now)
}

fn read_tail(path: &Path) -> String {
    let Ok(mut f) = File::open(path) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(READ_TAIL);
    if start > 0 && f.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() {
        return String::new();
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    if start > 0 {
        // The first line was cut by the seek.
        match text.find('\n') {
            Some(i) => text[i + 1..].to_string(),
            None => String::new(),
        }
    } else {
        text
    }
}

fn parse(text: &str, cwd: &str, now: u64) -> RunLog {
    let mut log = RunLog::default();
    let mut ok: HashSet<&str> = HashSet::new();
    let mut bad: HashSet<&str> = HashSet::new();

    for line in text.lines() {
        let mut f = line.splitn(4, '\t');
        let (Some(epoch), Some(status), Some(dir), Some(cmd)) =
            (f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let cmd = cmd.trim();
        let Ok(status) = status.parse::<u32>() else {
            continue;
        };
        if cmd.is_empty() {
            continue;
        }
        // 128+ means killed by a signal (Ctrl-C on a dev server, a closed
        // pipe): not a sign the command is wrong.
        match status {
            0 => {
                ok.insert(cmd);
            }
            1..=127 => {
                bad.insert(cmd);
            }
            _ => {}
        }
        if dir == cwd {
            if let Ok(epoch) = epoch.parse::<u64>() {
                // A clock set back makes epochs from the future: count as now.
                let age = now.saturating_sub(epoch) as f64;
                *log.here.entry(cmd.to_string()).or_insert(0.0) +=
                    0.5_f64.powf(age / HALF_LIFE_SECS);
            }
        }
    }
    log.here.retain(|_, score| *score >= FORGET_BELOW);

    log.failed = bad
        .into_iter()
        .filter(|c| !ok.contains(c))
        .map(str::to_string)
        .collect();
    log
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_only_this_directory() {
        let log = parse(
            "1\t0\t/a\tcargo test\n2\t0\t/b\tnpm test\n3\t0\t/a\tcargo test\n",
            "/a",
            3,
        );
        assert!(log.here["cargo test"] > 1.0);
        assert!(!log.here.contains_key("npm test"));
    }

    #[test]
    fn failed_means_never_succeeded() {
        let log = parse(
            "1\t127\t/a\tgti status\n2\t1\t/a\tmake\n3\t0\t/a\tmake\n4\t130\t/a\tnpm run dev\n",
            "/a",
            4,
        );
        assert!(log.failed.contains("gti status"));
        assert!(!log.failed.contains("make"));
        assert!(!log.failed.contains("npm run dev"));
    }

    #[test]
    fn tabs_in_command_kept_bad_lines_skipped() {
        let log = parse("garbage\n1\t0\t/a\tprintf 'a\tb'\n", "/a", 1);
        assert!(log.here.contains_key("printf 'a\tb'"));
        assert_eq!(log.here.len(), 1);
    }

    #[test]
    fn old_runs_fade_and_are_forgotten() {
        let day = 86400;
        let now = 400 * day;
        let text = format!(
            "{}\t0\t/a\tmake old\n{}\t0\t/a\tmake recent\n{}\t0\t/a\tmake ancient\n",
            now - 30 * day,
            now - day,
            now - 300 * day,
        );
        let log = parse(&text, "/a", now);
        assert!(log.here["make recent"] > log.here["make old"]);
        assert!(!log.here.contains_key("make ancient"));
    }

    #[test]
    fn frequent_beats_one_off_of_same_age() {
        let log = parse(
            "100\t0\t/a\tcargo test\n100\t0\t/a\tcargo test\n100\t0\t/a\tcargo run\n",
            "/a",
            100,
        );
        assert!(log.here["cargo test"] > log.here["cargo run"]);
    }
}
