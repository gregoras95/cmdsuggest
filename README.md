# cmdsuggest

Inline command suggestions for **bash**, ranked from your shell history + current
directory. Zero deps, ~330 KB, instant. Nothing runs until you press Enter.

## How it ranks

- **History** (`~/.bash_history`): by frequency, weighted toward recent commands.
- **Context**: marker files in the current dir map to relevant commands
  (`Cargo.toml` → `cargo build`, `.git` → `git status`, plus npm/make/docker/go/python).
- Scores add when both agree.

## Install

Any Linux distro, x86_64 or arm64, bash 5.1+. No Rust needed:

```sh
curl -fsSL https://raw.githubusercontent.com/gregoras95/cmdsuggest/main/install.sh | sh
```

This downloads a static binary from the latest GitHub release, checks its
sha256, puts it in `~/.local/bin` and adds one line to `~/.bashrc`. Open a new
terminal and start typing.

Installer options go after `sh -s --`, e.g. `... | sh -s -- --picker`:

| Option | |
|---|---|
| `--picker` | also bind Ctrl-Space / Ctrl-G (fzf picker) |
| `--prefix DIR` | install to `DIR/bin` instead of `~/.local/bin` |
| `--version vX.Y.Z` | a specific release instead of the latest |
| `--source` | build with cargo instead of downloading |
| `--no-setup` | leave `~/.bashrc` alone |
| `--uninstall` | remove the binary and the `~/.bashrc` line |

With no matching binary (other CPU, no release yet) it builds from source with
cargo instead.

### Manual

```sh
cargo build --release                      # or download a binary from Releases
./target/release/cmdsuggest setup          # adds the line below to ~/.bashrc
```

The line `setup` adds (or add it yourself):

```sh
eval "$(cmdsuggest init bash)"
```

`init` prints the shell integration with the binary's own path filled in, so
it works whether or not `cmdsuggest` is on `PATH`. `cmdsuggest setup
--uninstall` removes the line.

### Releasing

Push a tag: `git tag v0.1.0 && git push --tags`. CI builds static musl binaries
for x86_64 and aarch64 and publishes them as a release, which the installer
picks up.

## Usage

A dim suggestion appears after your cursor as you type. Right-arrow, End,
Ctrl-E or Ctrl-F accepts it. Nothing runs until you press Enter.

Settings, set in `~/.bashrc` before the `eval` line:

| Variable | Default | |
|---|---|---|
| `CMDSUGGEST_BIN` | path baked in by `init` | binary to call |
| `CMDSUGGEST_DIM` | `$'\e[2m'` (faint) | try `$'\e[90m'` if your terminal ignores faint |
| `CMDSUGGEST_DELAY` | `0.02` | seconds before the ghost is painted |

Toggle at runtime: `cmdsuggest_inline_off` / `cmdsuggest_inline_on`.

Limits: the ghost assumes the line fits on one screen row, and Tab completion can
leave ghost residue until the next key.

### Picker keys (optional)

```sh
eval "$(cmdsuggest init bash --picker)"
# also binds Ctrl-Space (take top suggestion) and Ctrl-G (fzf picker; needs fzf)
```

## CLI

```sh
cmdsuggest              # ranked list for cwd
cmdsuggest git          # filter by prefix
cmdsuggest --complete -- "git st"   # one best match (drives ghost text)
cmdsuggest init bash [--picker]     # print bash setup for eval
cmdsuggest setup [--picker]         # add the eval line to ~/.bashrc
```

## Layout

```
src/history.rs   history parse + scoring
src/context.rs   directory detection + rules
src/rank.rs      merge + rank
src/main.rs      CLI
shell/           bash integrations
```
