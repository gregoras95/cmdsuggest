# cmdsuggest

Inline command suggestions from your shell history + current directory, like
zsh-autosuggestions but ranked by both. Zero deps, ~330 KB, instant. Nothing
runs until you press Enter.

## How it ranks

- **History** (`~/.bash_history`, `~/.zsh_history`): by frequency, weighted toward recent commands.
- **Context**: marker files in the current dir map to relevant commands
  (`Cargo.toml` → `cargo build`, `.git` → `git status`, plus npm/make/docker/go/python).
- Scores add when both agree.

## Build

```sh
cargo build --release   # -> target/release/cmdsuggest
```

Put the binary on `PATH`. Set `CMDSUGGEST_BIN=/abs/path` to point the shell
scripts elsewhere.

## Inline ghost text

Dim suggestion appears after your cursor as you type. Accept with Right-arrow or End.

**zsh** (`~/.zshrc`):

```sh
source /path/to/cmdsuggest/shell/cmdsuggest-inline.zsh
```

Native, flicker-free. Don't source it with zsh-autosuggestions (they'd clash).

**bash** (`~/.bashrc`, 4.3+):

```sh
source /path/to/cmdsuggest/shell/cmdsuggest-inline.bash
```

bash's readline has no ghost-text region, so this hand-paints one with ANSI. It
works but may flicker and assumes single-line input. For flicker-free bash, use
ble.sh.

## Keybind widget (alternative)

```sh
source /path/to/cmdsuggest/shell/cmdsuggest.zsh   # or .bash
# Ctrl-Space  accept top suggestion   Ctrl-G  fzf picker
```

## CLI

```sh
cmdsuggest              # ranked list for cwd
cmdsuggest git          # filter by prefix
cmdsuggest --complete -- "git st"   # one best match (drives ghost text)
```

## Layout

```
src/history.rs   history parse + scoring
src/context.rs   directory detection + rules
src/rank.rs      merge + rank
src/main.rs      CLI
shell/           zsh + bash integrations
```
