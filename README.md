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
cmdsuggest --complete -- "git st"   # ONE best full command; empty prefix = no output
                                    # (drives inline ghost text)
```

## Shell integration

Put the binary on `PATH`. Two flavours:

- **Inline ghost text** (like zsh-autosuggestions / ble.sh): dim suggestion
  appears after your cursor as you type; accept with Right-arrow or End.
- **Keybind widget**: press a key to pull suggestions on demand.

Override the binary path anywhere with `CMDSUGGEST_BIN=/abs/path/cmdsuggest`.

### Inline ghost text — zsh (`~/.zshrc`)

```sh
source /path/to/cmdsuggest/shell/cmdsuggest-inline.zsh
# Right-arrow / End  accept the whole suggestion
# Alt-f              accept one word
```

Uses zsh's native `POSTDISPLAY` + `region_highlight`, driven on
`line-pre-redraw` — the same mechanism zsh-autosuggestions uses. Do **not**
source it alongside zsh-autosuggestions (they'd both drive `POSTDISPLAY`).

### Inline ghost text — bash (`~/.bashrc`, bash 4.3+)

```sh
source /path/to/cmdsuggest/shell/cmdsuggest-inline.bash
# Right-arrow / End  accept
# cmdsuggest_inline_off / cmdsuggest_inline_on  toggle at runtime
```

**Why bash is a compromise:** readline has no ghost-text region and no
per-keystroke hook (that gap is exactly why ble.sh exists). This script fakes it
by binding every printable key and hand-painting a dim tail with raw ANSI, then
repositioning the cursor. It works, but:

- may flicker on fast typing;
- assumes the input stays on one screen row (wrapped/multiline lines misplace the ghost);
- can conflict with other prompt tools that repaint the line.

For flicker-free bash ghost text, run ble.sh and wire cmdsuggest as a suggestion
source instead.

### Keybind widget (either shell)

```sh
source /path/to/cmdsuggest/shell/cmdsuggest.zsh    # or .bash
# Ctrl-Space  accept top suggestion for what you've typed
# Ctrl-G      fzf picker over the full list (if fzf installed)
```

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
