#!/bin/sh
# cmdsuggest installer for Linux. No Rust needed when a release exists.
#
#   curl -fsSL https://raw.githubusercontent.com/gregoras95/cmdsuggest/main/install.sh | sh
#   curl -fsSL .../install.sh | sh -s -- --picker      # pass options like this
#   ./install.sh [options]                              # from a clone
#
# Options:
#   --picker          also bind Ctrl-Space / Ctrl-G (fzf picker)
#   --prefix DIR      install to DIR/bin (default ~/.local)
#   --version vX.Y.Z  install that release (default latest)
#   --source          build with cargo instead of downloading
#   --no-setup        do not touch ~/.bashrc
#   --uninstall       remove the binary and the ~/.bashrc line
#
# It downloads a static binary from GitHub Releases, checks its sha256, puts it
# in ~/.local/bin and adds one line to ~/.bashrc. If no binary fits this
# machine, it builds from source with cargo.

set -eu

REPO=gregoras95/cmdsuggest
PREFIX=${CMDSUGGEST_PREFIX:-$HOME/.local}
VERSION=latest
PICKER=
FROM_SOURCE=
SETUP=1
UNINSTALL=

say() { printf 'cmdsuggest: %s\n' "$*"; }
# Inline, not read from "$0": under `curl ... | sh`, $0 is just "sh".
usage() {
  cat <<'EOF'
cmdsuggest installer for Linux.

  curl -fsSL https://raw.githubusercontent.com/gregoras95/cmdsuggest/main/install.sh | sh
  curl -fsSL .../install.sh | sh -s -- --picker      # pass options like this
  ./install.sh [options]                              # from a clone

Options:
  --picker          also bind Ctrl-Space / Ctrl-G (fzf picker)
  --prefix DIR      install to DIR/bin (default ~/.local)
  --version vX.Y.Z  install that release (default latest)
  --source          build with cargo instead of downloading
  --no-setup        do not touch ~/.bashrc
  --uninstall       remove the binary and the ~/.bashrc line
  -h, --help        show this help
EOF
}
die() { say "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case $1 in
    --picker) PICKER=--picker ;;
    --prefix) [ $# -ge 2 ] || die "--prefix needs a directory"; PREFIX=$2; shift ;;
    --version) [ $# -ge 2 ] || die "--version needs a tag"; VERSION=$2; shift ;;
    --source) FROM_SOURCE=1 ;;
    --no-setup) SETUP= ;;
    --uninstall) UNINSTALL=1 ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
  shift
done

BIN_DIR=$PREFIX/bin
BIN=$BIN_DIR/cmdsuggest

if [ -n "$UNINSTALL" ]; then
  [ -x "$BIN" ] && "$BIN" setup --uninstall
  rm -f "$BIN"
  say "removed $BIN"
  exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' INT TERM

fetch() { # URL DEST
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$2" "$1"
  else
    say "need curl or wget to download"
    return 1
  fi
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d' ' -f1
  else
    die "need sha256sum or shasum to check the download"
  fi
}

download() {
  [ "$(uname -s)" = Linux ] || return 1
  case $(uname -m) in
    x86_64 | amd64) arch=x86_64 ;;
    aarch64 | arm64) arch=aarch64 ;;
    *) say "no prebuilt binary for $(uname -m)"; return 1 ;;
  esac
  if [ "$VERSION" = latest ]; then
    base=https://github.com/$REPO/releases/latest/download
  else
    base=https://github.com/$REPO/releases/download/$VERSION
  fi
  asset=cmdsuggest-$arch-linux
  say "downloading $asset ($VERSION)"
  fetch "$base/$asset" "$tmp/cmdsuggest" || return 1
  fetch "$base/$asset.sha256" "$tmp/sum" || return 1
  [ "$(cut -d' ' -f1 "$tmp/sum")" = "$(sha256 "$tmp/cmdsuggest")" ] ||
    die "checksum mismatch for $asset; not installing"
}

build() {
  command -v cargo >/dev/null 2>&1 ||
    die "cannot build: cargo not found (get Rust from https://rustup.rs)"
  here=$(cd "$(dirname "$0")" 2>/dev/null && pwd) || here=
  if [ -n "$here" ] && grep -qs '^name = "cmdsuggest"' "$here/Cargo.toml"; then
    say "building from $here"
    cargo build --release --locked --manifest-path "$here/Cargo.toml"
    cp "$here/target/release/cmdsuggest" "$tmp/cmdsuggest"
  else
    say "building from https://github.com/$REPO"
    if [ "$VERSION" = latest ]; then
      cargo install --locked --git "https://github.com/$REPO" --root "$tmp/root"
    else
      cargo install --locked --git "https://github.com/$REPO" --tag "$VERSION" --root "$tmp/root"
    fi
    cp "$tmp/root/bin/cmdsuggest" "$tmp/cmdsuggest"
  fi
}

if [ -n "$FROM_SOURCE" ]; then
  build
elif ! download; then
  say "download failed, building from source instead"
  build
fi

chmod 755 "$tmp/cmdsuggest"
mkdir -p "$BIN_DIR"
# Copy beside the target, then rename: safe even if the old binary is running.
cp "$tmp/cmdsuggest" "$BIN_DIR/.cmdsuggest.new"
mv -f "$BIN_DIR/.cmdsuggest.new" "$BIN"
say "installed $BIN"

if command -v bash >/dev/null 2>&1; then
  bash -c '[ "${BASH_VERSINFO[0]}${BASH_VERSINFO[1]}" -ge 51 ] 2>/dev/null' ||
    say "warning: inline suggestions need bash 5.1+, found $(bash -c 'echo $BASH_VERSION')"
fi

if [ -n "$SETUP" ]; then
  "$BIN" setup $PICKER
else
  say "add this to ~/.bashrc: eval \"\$('$BIN' init bash $PICKER)\""
fi
