# cmdsuggest

Inline command suggestions for **bash**, ranked from your shell history + current
directory. Zero deps, ~330 KB, instant. Nothing runs until you press Enter.

## How it ranks

- **History** (`~/.bash_history`): by frequency, weighted toward recent commands.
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

A dim suggestion appears after your cursor as you type. Accept with Right-arrow
or End. Add to `~/.bashrc` (bash 4.3+):

```sh
source /path/to/cmdsuggest/shell/cmdsuggest-inline.bash
```

Toggle at runtime: `cmdsuggest_inline_off` / `cmdsuggest_inline_on`.

bash's readline has no ghost-text region, so this hand-paints one with ANSI. It
works but may flicker on fast typing and assumes single-line input. For
flicker-free ghost text, use ble.sh.

## Keybind widget (alternative)

```sh
source /path/to/cmdsuggest/shell/cmdsuggest.bash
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
shell/           bash integrations
```
