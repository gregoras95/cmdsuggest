//! Directory-context detection.
//!
//! Looks at marker files in the current directory to guess what kind of project
//! this is, then proposes commands that make sense here (build, test, run, ...).
//! These are static rules — no network, no execution.

use std::path::Path;

/// A detected project trait. A directory can have several at once
/// (e.g. a Rust repo that is also a git repo).
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Ctx {
    Git,
    Rust,
    Node,
    Python,
    Make,
    Docker,
    Go,
}

/// Detect all context traits present in `dir`.
pub fn detect(dir: &Path) -> Vec<Ctx> {
    let mut out = Vec::new();
    let has = |name: &str| dir.join(name).exists();

    if has(".git") {
        out.push(Ctx::Git);
    }
    if has("Cargo.toml") {
        out.push(Ctx::Rust);
    }
    if has("package.json") {
        out.push(Ctx::Node);
    }
    if has("pyproject.toml") || has("requirements.txt") || has("setup.py") {
        out.push(Ctx::Python);
    }
    if has("Makefile") || has("makefile") {
        out.push(Ctx::Make);
    }
    if has("Dockerfile")
        || has("docker-compose.yml")
        || has("docker-compose.yaml")
        || has("compose.yml")
        || has("compose.yaml")
    {
        out.push(Ctx::Docker);
    }
    if has("go.mod") {
        out.push(Ctx::Go);
    }
    out
}

/// Map detected traits to candidate commands, best-guess first within each.
pub fn suggestions(ctx: &[Ctx]) -> Vec<String> {
    let mut cmds = Vec::new();
    for c in ctx {
        let list: &[&str] = match c {
            Ctx::Git => &[
                "git status",
                "git add -A && git commit",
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
            Ctx::Node => &[
                "npm install",
                "npm run dev",
                "npm test",
                "npm run build",
                "npm start",
            ],
            Ctx::Python => &[
                "python -m venv .venv",
                "pip install -r requirements.txt",
                "pytest",
                "python -m pytest",
            ],
            Ctx::Make => &["make", "make test", "make build", "make clean"],
            Ctx::Docker => &[
                "docker compose up -d",
                "docker compose down",
                "docker build -t app .",
                "docker ps",
            ],
            Ctx::Go => &["go build ./...", "go test ./...", "go run .", "go mod tidy"],
        };
        cmds.extend(list.iter().map(|s| s.to_string()));
    }
    cmds
}
