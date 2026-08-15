# cmdsuggest

Suggests terminal commands from your **shell history** + **current directory context**.
Zero dependencies, ~330 KB binary, instant startup. Prints suggestions to stdout;
a shell widget puts the chosen one on your command line — it never auto-runs anything.

## How it ranks

- **History** (`~/.bash_history`, `~/.zsh_history`): each command scored by
  frequency, weighted so *recent* commands count more (quadratic recency bonus).
- **Context**: marker files in the current dir (`Cargo.toml`, `package.json`,
  `.git`, `Makefile`, `Dockerfile`, `go.mod`, Python files) map to relevant
  commands (`cargo build`, `npm run dev`, `git status`, …).
- Scores **add** when history and context agree, so a command you actually use
  in this kind of project ranks at the top.

## Build

```sh
cargo build --release
# binary: target/release/cmdsuggest
```

## CLI

```sh
cmdsuggest                 # top suggestions for cwd, best first
cmdsuggest git             # only suggestions starting with "git"
cmdsuggest --limit 5       # cap output
cmdsuggest -- "git st"     # everything after -- is a prefix (used by widgets)
```

## Shell integration

Put the binary on `PATH`, then source the widget for your shell.

### zsh (`~/.zshrc`)

```sh
source /path/to/cmdsuggest/shell/cmdsuggest.zsh
# Ctrl-Space  accept top suggestion for what you've typed
# Ctrl-G      fzf picker over the full list (if fzf installed)
```

### bash (`~/.bashrc`)

```sh
source /path/to/cmdsuggest/shell/cmdsuggest.bash
# same bindings
```

Override the binary path with `CMDSUGGEST_BIN=/abs/path/cmdsuggest`.
Rebind keys after sourcing if the defaults clash.

## Design notes

- No network, no telemetry, no execution — output is text only.
- Safe by construction: the widget inserts onto the command line; **you** press
  Enter. Nothing runs on its own.
- Tuning lives in `src/rank.rs` (`CTX_BASE`) and `src/history.rs` (recency curve).

## Layout

```
src/main.rs      arg parsing + wiring
src/history.rs   history parsing + frequency/recency scoring
src/context.rs   directory-marker detection + command rules
src/rank.rs      merge history + context into one ranked list
shell/           zsh + bash widgets
```
