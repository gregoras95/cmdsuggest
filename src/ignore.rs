//! `CMDSUGGEST_IGNORE`: colon-separated glob patterns, like bash's HISTIGNORE.
//! A command matching any of them is never suggested. `*` matches any run of
//! characters and `?` one character; the whole command must match.

pub struct Ignore(Vec<String>);

impl Ignore {
    pub fn new(spec: &str) -> Self {
        Ignore(
            spec.split(':')
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect(),
        )
    }

    pub fn matches(&self, cmd: &str) -> bool {
        self.0.iter().any(|p| glob(p, cmd))
    }
}

fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    // Where to resume after the last `*`: (pattern index, text index).
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi + 1, ti));
            pi += 1;
        } else if let Some((sp, st)) = star {
            // Let the `*` swallow one more character and retry.
            pi = sp;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob("*", "anything"));
        assert!(glob("*TOKEN=*", "export GH_TOKEN=abc"));
        assert!(glob("ls", "ls"));
        assert!(!glob("ls", "ls -l"));
        assert!(glob("l?", "ls"));
        assert!(glob("a*b*c", "axxbyyc"));
        assert!(!glob("a*b*c", "axxbyy"));
    }

    #[test]
    fn colon_list() {
        let ig = Ignore::new("*password*::mysql -p*");
        assert!(ig.matches("echo password123"));
        assert!(ig.matches("mysql -proot"));
        assert!(!ig.matches("ls"));
        assert!(!Ignore::new("").matches("ls"));
    }
}
