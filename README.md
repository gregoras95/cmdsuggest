# cmdsuggest

Inline command suggestions for **bash**, ranked from your shell history + current
directory. Zero deps, ~480 KB, instant. Nothing runs until you press Enter.

## Usage

A dim suggestion appears after your cursor as you type. Right-arrow, End,
Ctrl-E or Ctrl-F accepts it; Alt-F or Ctrl-Right accepts one word.

Toggle at runtime: `cmdsuggest_inline_off` / `cmdsuggest_inline_on`.

## Install

Any Linux distro, x86_64 or arm64, bash 5.1+. No Rust needed:

```sh
curl -fsSL https://raw.githubusercontent.com/gregoras95/cmdsuggest/main/install.sh | sh
```

This puts the binary in `~/.local/bin` and adds one line to `~/.bashrc`. Open a
new terminal and start typing.

Installer options go after `sh -s --`, e.g. `... | sh -s -- --picker`:

| Option | |
|---|---|
| `--picker` | also bind Ctrl-Space (take top suggestion) and Ctrl-G (fzf picker; needs fzf) |
| `--prefix DIR` | install to `DIR/bin` instead of `~/.local/bin` |
| `--version vX.Y.Z` | a specific release instead of the latest |
| `--source` | build with cargo instead of downloading |
| `--no-setup` | leave `~/.bashrc` alone |
| `--uninstall` | remove the binary and the `~/.bashrc` line |

### Manual

```sh
cargo build --release
./target/release/cmdsuggest setup   # adds the line below to ~/.bashrc
```

```sh
eval "$(cmdsuggest init bash)"
```

## How it ranks

- **Current directory**: commands you ran here rank first. A command run here
  once fades over a few weeks; one you run often stays.
- **History**: by frequency, weighted toward recent commands. Commands from
  this session show up at once.
- **Context**: marker files in this directory or above it, up to the git
  root, map to commands (`Cargo.toml` → `cargo build`, `.git` → `git status`,
  plus docker/go/nix/python). `Makefile` and `requirements.txt` count only in
  this directory, since `make` and `pip install -r` don't look above it. A
  git repo at `~` (dotfiles) doesn't count as a project root. `package.json`
  scripts become `pnpm run dev` and the like, with npm, pnpm, yarn or bun
  picked from the lockfile; `uv.lock` and `poetry.lock` pick uv or poetry.
- **Paths**: with no command match, the last word completes as a file or
  directory (`cd pr` → `cd projects/`).

Commands that never succeeded (typos, `command not found`) are never suggested.
Where and how each command ran is kept in a private run log,
`~/.local/share/cmdsuggest/log`.

## Settings

Set in `~/.bashrc` before the `eval` line:

| Variable | Default | |
|---|---|---|
| `CMDSUGGEST_DIM` | `$'\e[2m'` (faint) | try `$'\e[90m'` if your terminal ignores faint |
| `CMDSUGGEST_IGNORE` | empty | colon-separated globs never suggested, like `HISTIGNORE`, e.g. `'*TOKEN=*:*password*'` |
| `CMDSUGGEST_LOG` | `~/.local/share/cmdsuggest/log` | run log path |
| `CMDSUGGEST_RECORD` | `1` | `0` stops writing the run log |
| `CMDSUGGEST_BIN` | path baked in by `init` | binary to call |

How it draws: at each prompt a small line editor built into the binary takes
the line. It handles typing, cursor and word moves, Backspace/Delete, Ctrl-K/U/W/Y,
Ctrl-T, history (Up/Down, Ctrl-P/N), paste, Enter and Ctrl-C itself, and redraws
only what changed, so the cursor never jumps. Other keys (Tab, Ctrl-R, Ctrl-L,
your own bindings) go to readline as usual; Tab and Ctrl-L come back to the
editor afterwards.

Limits: emacs mode only (`set -o vi` turns it off). A ghost longer than the
rest of the screen row is cut off there. After Ctrl-R, or a multi-line command
from history or paste, plain readline edits the line until the next prompt.

## CLI

```sh
cmdsuggest                             # ranked list for cwd
cmdsuggest git                         # filter by prefix
cmdsuggest init bash [--picker]        # print bash setup for eval
cmdsuggest setup [--picker]            # add the eval line to ~/.bashrc
cmdsuggest setup --uninstall           # remove it
cmdsuggest update [--version vX.Y.Z]   # rerun the latest release's installer
cmdsuggest --version
```
