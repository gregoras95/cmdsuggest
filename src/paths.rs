//! Path fallback for inline ghost text: when nothing in history or context
//! matches, complete the last word as a file or directory name.

use std::fs;
use std::path::{Path, PathBuf};

/// Characters that would need quoting in a file name; such names are skipped
/// rather than guessing how the user quotes. Spaces are escaped with `\`.
const NEEDS_QUOTING: &[char] = &[
    '\'', '"', '\\', '$', '`', '!', '*', '?', '[', ']', '(', ')', '{', '}', '&', ';', '|', '<',
    '>', '#', '~', '\t', '\n',
];

/// The whole line completed with a path, or None.
pub fn complete(line: &str, cwd: &Path, home: &Path) -> Option<String> {
    // Only arguments, not the command word.
    let (head, word) = line.rsplit_once(' ')?;
    // A word the user already quoted or escaped is left alone (`~` is fine:
    // resolve() expands a leading ~/).
    if word.is_empty() || word.chars().any(|c| c != '~' && NEEDS_QUOTING.contains(&c)) {
        return None;
    }
    let dirs_only = matches!(
        head.split_whitespace().next(),
        Some("cd" | "pushd" | "rmdir")
    );

    let (dir_part, base) = match word.rfind('/') {
        Some(i) => (&word[..=i], &word[i + 1..]),
        None => ("", word),
    };
    let dir = resolve(dir_part, cwd, home)?;

    let mut best: Option<(String, bool)> = None;
    for entry in fs::read_dir(&dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(base)
            || (name.starts_with('.') && !base.starts_with('.'))
            || name.contains(NEEDS_QUOTING)
        {
            continue;
        }
        let is_dir = entry.path().is_dir();
        if (dirs_only && !is_dir) || (name == base && !is_dir) {
            continue;
        }
        if best.as_ref().is_none_or(|(b, _)| name < *b) {
            best = Some((name, is_dir));
        }
    }
    let (name, is_dir) = best?;
    let mut tail = name[base.len()..].replace(' ', "\\ ");
    if is_dir {
        tail.push('/');
    }
    Some(format!("{line}{tail}"))
}

fn resolve(dir_part: &str, cwd: &Path, home: &Path) -> Option<PathBuf> {
    if dir_part.is_empty() {
        return Some(cwd.to_path_buf());
    }
    if let Some(rest) = dir_part.strip_prefix("~/") {
        return Some(home.join(rest));
    }
    if dir_part.contains('~') {
        return None;
    }
    let p = Path::new(dir_part);
    Some(if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> PathBuf {
        let d = std::env::temp_dir().join(format!("cmdsuggest-paths-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("Projects/sub")).unwrap();
        fs::create_dir_all(d.join(".hidden")).unwrap();
        fs::write(d.join("Pictures.txt"), "").unwrap();
        fs::write(d.join("my notes.md"), "").unwrap();
        d
    }

    #[test]
    fn completes_files_and_dirs() {
        let d = tree();
        let c = |l: &str| complete(l, &d, &d);
        assert_eq!(c("ls Pi").as_deref(), Some("ls Pictures.txt"));
        assert_eq!(c("ls Pr").as_deref(), Some("ls Projects/"));
        assert_eq!(c("ls Projects/s").as_deref(), Some("ls Projects/sub/"));
        assert_eq!(c("cat my").as_deref(), Some("cat my\\ notes.md"));
        assert_eq!(c("ls ~/Pr").as_deref(), Some("ls ~/Projects/"));
        // cd wants a directory: Pictures.txt sorts first but is skipped.
        assert_eq!(c("cd P").as_deref(), Some("cd Projects/"));
        // No command words, no hidden files unless asked, no empty word.
        assert_eq!(c("Pr"), None);
        assert_eq!(c("ls .h").as_deref(), Some("ls .hidden/"));
        assert_eq!(c("ls h"), None);
        assert_eq!(c("ls "), None);
        let _ = fs::remove_dir_all(&d);
    }
}
