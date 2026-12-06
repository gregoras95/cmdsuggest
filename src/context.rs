//! Directory-context detection.
//!
//! Looks at marker files in the current directory and its parents, up to the
//! git root, to guess what kind of project this is, then proposes commands that
//! make sense here (build, test, run, ...). Lockfiles pick the package manager
//! and `package.json` scripts become `<pm> run <script>`. No network, no
//! execution.

use std::fs;
use std::path::Path;

/// A detected project trait. A directory can have several at once
/// (e.g. a Rust repo that is also a git repo).
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Ctx {
    Git,
    Rust,
    Node { pm: Pm, scripts: Vec<String> },
    Python(Py),
    Make,
    Docker,
    Go,
    Nix,
}

/// JavaScript package manager.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Pm {
    Npm,
    Pnpm,
    Yarn,
    Bun,
}

/// Python project tool.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Py {
    Pip,
    /// pip with a requirements.txt in the current directory.
    PipRequirements,
    Poetry,
    Uv,
}

/// At most this many `package.json` scripts are suggested.
const MAX_SCRIPTS: usize = 15;

/// Scripts suggested before the others, in this order.
const MAIN_SCRIPTS: [&str; 4] = ["dev", "test", "build", "start"];

/// Detect all context traits for `cwd`. Each trait comes from the nearest
/// directory that has its marker.
pub fn detect(cwd: &Path) -> Vec<Ctx> {
    detect_in(cwd, std::env::var_os("HOME").as_deref().map(Path::new))
}

fn detect_in(cwd: &Path, home: Option<&Path>) -> Vec<Ctx> {
    let dirs = search_dirs(cwd, home);
    let has = |dir: &Path, names: &[&str]| names.iter().any(|n| dir.join(n).exists());
    // Index of the nearest directory with any of `names`.
    let nearest = |names: &[&str]| dirs.iter().position(|d| has(d, names));
    let mut out = Vec::new();

    if nearest(&[".git"]).is_some() {
        out.push(Ctx::Git);
    }
    if nearest(&["Cargo.toml"]).is_some() {
        out.push(Ctx::Rust);
    }
    if let Some(i) = nearest(&["package.json"]) {
        let pkg =
            parse_package(&fs::read_to_string(dirs[i].join("package.json")).unwrap_or_default());
        // A workspace keeps its lockfile at the root, above the package.
        let from_lock = dirs[i..].iter().find_map(|d| {
            [
                ("pnpm-lock.yaml", Pm::Pnpm),
                ("yarn.lock", Pm::Yarn),
                ("bun.lockb", Pm::Bun),
                ("bun.lock", Pm::Bun),
                ("package-lock.json", Pm::Npm),
            ]
            .into_iter()
            .find(|(f, _)| d.join(f).exists())
            .map(|(_, pm)| pm)
        });
        let pm = pkg.manager.or(from_lock).unwrap_or(Pm::Npm);
        out.push(Ctx::Node {
            pm,
            scripts: pkg.scripts,
        });
    }
    // `pip install -r requirements.txt` only works next to the file, so
    // requirements.txt counts in the current directory alone.
    let requirements = cwd.join("requirements.txt").exists();
    let py_root = nearest(&["pyproject.toml", "setup.py"]).or(requirements.then_some(0));
    if let Some(i) = py_root {
        let pip = if requirements {
            Py::PipRequirements
        } else {
            Py::Pip
        };
        let py = dirs[i..]
            .iter()
            .find_map(|d| {
                if d.join("uv.lock").exists() {
                    Some(Py::Uv)
                } else if d.join("poetry.lock").exists() {
                    Some(Py::Poetry)
                } else {
                    None
                }
            })
            .unwrap_or(pip);
        out.push(Ctx::Python(py));
    }
    // make does not look in parent directories, so neither does this.
    if has(cwd, &["Makefile", "makefile", "GNUmakefile"]) {
        out.push(Ctx::Make);
    }
    if nearest(&[
        "Dockerfile",
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.yml",
        "compose.yaml",
    ])
    .is_some()
    {
        out.push(Ctx::Docker);
    }
    if nearest(&["go.mod", "go.work"]).is_some() {
        out.push(Ctx::Go);
    }
    if nearest(&["flake.nix"]).is_some() {
        out.push(Ctx::Nix);
    }
    out
}

/// `cwd` and its parents up to the git root. Outside a git repo, `cwd` alone:
/// a stray package.json in $HOME says nothing about an unrelated directory.
/// A git repo at $HOME itself (dotfiles) counts as outside a repo.
fn search_dirs<'a>(cwd: &'a Path, home: Option<&Path>) -> Vec<&'a Path> {
    let up: Vec<&Path> = cwd.ancestors().collect();
    match up.iter().position(|d| d.join(".git").exists()) {
        Some(root) if Some(up[root]) != home => up[..=root].to_vec(),
        _ => vec![cwd],
    }
}

/// Map detected traits to candidate commands, best-guess first within each.
pub fn suggestions(ctx: &[Ctx]) -> Vec<String> {
    let mut cmds = Vec::new();
    for c in ctx {
        let list: &[&str] = match c {
            Ctx::Git => &[
                "git status",
                "git commit",
                "git pull",
                "git push",
                "git log --oneline -20",
                "git diff",
            ],
            Ctx::Rust => &[
                "cargo build",
                "cargo test",
                "cargo run",
                "cargo check",
                "cargo clippy",
                "cargo fmt",
            ],
            Ctx::Node { pm, scripts } => {
                cmds.extend(node_commands(*pm, scripts));
                continue;
            }
            Ctx::Python(Py::PipRequirements) => &[
                "python -m venv .venv",
                "pip install -r requirements.txt",
                "pytest",
                "python -m pytest",
            ],
            Ctx::Python(Py::Pip) => &["pytest", "python -m pytest"],
            Ctx::Python(Py::Poetry) => &["poetry install", "poetry run pytest", "poetry lock"],
            Ctx::Python(Py::Uv) => &["uv sync", "uv run pytest", "uv lock"],
            Ctx::Make => &["make", "make test", "make build", "make clean"],
            Ctx::Docker => &[
                "docker compose up -d",
                "docker compose down",
                "docker build -t app .",
                "docker ps",
            ],
            Ctx::Go => &["go build ./...", "go test ./...", "go run .", "go mod tidy"],
            Ctx::Nix => &["nix develop", "nix build", "nix flake check"],
        };
        cmds.extend(list.iter().map(|s| s.to_string()));
    }
    cmds
}

/// `<pm> install`, then one command per script: the common ones first, the
/// rest in file order.
fn node_commands(pm: Pm, scripts: &[String]) -> Vec<String> {
    let name = match pm {
        Pm::Npm => "npm",
        Pm::Pnpm => "pnpm",
        Pm::Yarn => "yarn",
        Pm::Bun => "bun",
    };
    let mut ordered: Vec<&str> = MAIN_SCRIPTS
        .iter()
        .copied()
        .filter(|m| scripts.iter().any(|s| s == m))
        .collect();
    ordered.extend(
        scripts
            .iter()
            .map(String::as_str)
            .filter(|s| !MAIN_SCRIPTS.contains(s)),
    );
    ordered.truncate(MAX_SCRIPTS);

    let mut out = vec![format!("{name} install")];
    for s in ordered {
        // `bun test` runs bun's own test runner, not the script.
        out.push(match (pm, s) {
            (Pm::Npm | Pm::Pnpm | Pm::Yarn, "test" | "start") => format!("{name} {s}"),
            _ => format!("{name} run {s}"),
        });
    }
    out
}

#[derive(Debug, Default, PartialEq)]
struct Package {
    /// Script names a user would run (lifecycle hooks left out).
    scripts: Vec<String>,
    /// From the "packageManager" field, e.g. "pnpm@9.1.0".
    manager: Option<Pm>,
}

/// Read the "scripts" keys and "packageManager" out of a package.json. A
/// small scanner, not a JSON parser: it tracks strings and nesting depth,
/// which is all these two fields need. Broken JSON gives partial results.
fn parse_package(json: &str) -> Package {
    let b = json.as_bytes();
    let mut pkg = Package::default();
    let mut names: Vec<String> = Vec::new();
    let mut depth = 0usize;
    let mut scripts_depth: Option<usize> = None;
    // The top-level key whose value comes next, if it is one we want.
    let mut want: Option<&str> = None;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let (s, end) = read_string(json, i);
                i = end;
                let mut j = i;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < b.len() && b[j] == b':' {
                    if depth == 1 && (s == "scripts" || s == "packageManager") {
                        want = Some(if s == "scripts" { "scripts" } else { "pm" });
                    } else if scripts_depth == Some(depth) {
                        names.push(s);
                    }
                } else {
                    if want == Some("pm") {
                        pkg.manager = match s.split('@').next() {
                            Some("npm") => Some(Pm::Npm),
                            Some("pnpm") => Some(Pm::Pnpm),
                            Some("yarn") => Some(Pm::Yarn),
                            Some("bun") => Some(Pm::Bun),
                            _ => None,
                        };
                    }
                    want = None;
                }
                continue;
            }
            c @ (b'{' | b'[') => {
                depth += 1;
                if c == b'{' && want == Some("scripts") {
                    scripts_depth = Some(depth);
                }
                want = None;
            }
            b'}' | b']' => {
                if scripts_depth == Some(depth) {
                    scripts_depth = None;
                }
                depth = depth.saturating_sub(1);
            }
            b':' | b',' => {}
            c if c.is_ascii_whitespace() => {}
            _ => want = None,
        }
        i += 1;
    }

    pkg.scripts = names
        .iter()
        .filter(|n| is_runnable(n, &names))
        .cloned()
        .collect();
    pkg
}

/// The string starting at the quote at `start`, unescaped (enough for script
/// names), and the index just past its closing quote.
fn read_string(json: &str, start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut chars = json[start + 1..].char_indices();
    while let Some((k, c)) = chars.next() {
        match c {
            '"' => return (out, start + 1 + k + 1),
            '\\' => {
                if let Some((_, e)) = chars.next() {
                    out.push(e);
                }
            }
            _ => out.push(c),
        }
    }
    (out, json.len())
}

/// Leave out hooks npm runs by itself (`prebuild` when `build` exists,
/// `postinstall`, `prepare`, ...) and names that would need shell quoting.
fn is_runnable(name: &str, all: &[String]) -> bool {
    const LIFECYCLE: [&str; 8] = [
        "install",
        "preinstall",
        "postinstall",
        "prepare",
        "prepublish",
        "prepublishOnly",
        "prepack",
        "postpack",
    ];
    if name.is_empty() || LIFECYCLE.contains(&name) {
        return false;
    }
    let hook_of = |base: &str| all.iter().any(|n| n == base);
    if let Some(base) = name
        .strip_prefix("pre")
        .or_else(|| name.strip_prefix("post"))
    {
        if hook_of(base) {
            return false;
        }
    }
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || ":_-./@+".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A fresh empty directory under the system temp dir.
    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cmdsuggest-ctx-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(dir: &Path, name: &str, body: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(name), body).unwrap();
    }

    #[test]
    fn walks_up_to_git_root_only() {
        let base = tmp("walk");
        touch(&base, "Makefile", "");
        let repo = base.join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        touch(&repo, "Cargo.toml", "");
        let sub = repo.join("src/deep");
        fs::create_dir_all(&sub).unwrap();

        let got = detect_in(&sub, None);
        assert_eq!(got, vec![Ctx::Git, Ctx::Rust]);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn outside_git_only_cwd() {
        let base = tmp("nogit");
        touch(&base, "Makefile", "");
        let sub = base.join("sub");
        fs::create_dir_all(&sub).unwrap();
        assert!(detect_in(&sub, None).is_empty());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn workspace_lockfile_picks_pm() {
        let base = tmp("pm");
        fs::create_dir_all(base.join(".git")).unwrap();
        touch(&base, "pnpm-lock.yaml", "");
        let pkg = base.join("packages/web");
        touch(
            &pkg,
            "package.json",
            r#"{"scripts": {"dev": "vite", "lint": "eslint ."}}"#,
        );

        let got = detect_in(&pkg, None);
        assert_eq!(
            got[1],
            Ctx::Node {
                pm: Pm::Pnpm,
                scripts: vec!["dev".into(), "lint".into()]
            }
        );
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn package_manager_field_wins() {
        let pkg = parse_package(r#"{"packageManager": "yarn@4.1.0", "scripts": {}}"#);
        assert_eq!(pkg.manager, Some(Pm::Yarn));
    }

    #[test]
    fn scripts_only_from_top_level_scripts() {
        let pkg = parse_package(
            r#"{
              "name": "x",
              "config": {"scripts": {"nope": "1"}},
              "scripts": {
                "build": "tsc",
                "prebuild": "rm -rf dist",
                "postinstall": "patch-package",
                "test:unit": "vitest \"a\\b\"",
                "dev": "vite",
                "bad name": "x"
              },
              "dependencies": {"left-pad": "1"}
            }"#,
        );
        assert_eq!(pkg.scripts, vec!["build", "test:unit", "dev"]);
        assert_eq!(pkg.manager, None);
    }

    #[test]
    fn node_commands_order_and_bun() {
        let scripts: Vec<String> = ["lint", "test", "dev"].map(String::from).to_vec();
        assert_eq!(
            node_commands(Pm::Npm, &scripts),
            vec!["npm install", "npm run dev", "npm test", "npm run lint"]
        );
        assert_eq!(
            node_commands(Pm::Bun, &scripts),
            vec!["bun install", "bun run dev", "bun run test", "bun run lint"]
        );
    }

    #[test]
    fn python_tool_from_lockfile() {
        let base = tmp("py");
        touch(&base, "pyproject.toml", "");
        touch(&base, "uv.lock", "");
        assert_eq!(detect_in(&base, None), vec![Ctx::Python(Py::Uv)]);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn make_and_requirements_only_from_cwd() {
        let base = tmp("make");
        fs::create_dir_all(base.join(".git")).unwrap();
        touch(&base, "Makefile", "");
        touch(&base, "requirements.txt", "");
        let sub = base.join("src");
        fs::create_dir_all(&sub).unwrap();
        assert_eq!(detect_in(&sub, None), vec![Ctx::Git]);
        assert_eq!(
            detect_in(&base, None),
            vec![Ctx::Git, Ctx::Python(Py::PipRequirements), Ctx::Make]
        );
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn git_repo_at_home_is_not_a_project() {
        let home = tmp("home");
        fs::create_dir_all(home.join(".git")).unwrap();
        touch(&home, "package.json", "{}");
        let sub = home.join("Downloads/foo");
        fs::create_dir_all(&sub).unwrap();
        assert!(detect_in(&sub, Some(&home)).is_empty());
        assert_eq!(detect_in(&home, Some(&home))[0], Ctx::Git);
        fs::remove_dir_all(&home).unwrap();
    }
}
