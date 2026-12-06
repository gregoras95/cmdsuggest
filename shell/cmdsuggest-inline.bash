# cmdsuggest — inline ghost-text suggestions for plain bash (no ble.sh)
#
# Shows a dimmed suggestion after the cursor as you type. Right-arrow, End,
# Ctrl-E or Ctrl-F accepts it. Nothing runs until you press Enter.
#
# Install (in ~/.bashrc), bash 5.1+:
#   eval "$(cmdsuggest init bash)"
# or source this file directly, with cmdsuggest on PATH or CMDSUGGEST_BIN set.
#
# Settings (set before the line above):
#   CMDSUGGEST_BIN    path to the binary (default: cmdsuggest on PATH)
#   CMDSUGGEST_DIM    escape that starts the ghost (default \e[2m faint;
#                     use $'\e[90m' if your terminal ignores faint)
#   CMDSUGGEST_DELAY  seconds to wait before painting (default 0.02)
#
# Toggle at runtime: cmdsuggest_inline_off / cmdsuggest_inline_on
#
# How it works: every printable key is bound with `bind -x`. Readline wipes
# and redraws the line around each bind -x call, so anything printed during
# the call is lost. The handler therefore only updates READLINE_LINE and
# starts a detached painter that waits CMDSUGGEST_DELAY, checks it is still
# the latest keystroke, and prints the ghost after the cursor. The next
# keystroke's redraw wipes it again.
#
# Limits: the ghost assumes the input fits on one screen row. Tab completion
# can leave ghost residue until the next keystroke.

: "${CMDSUGGEST_BIN:=cmdsuggest}"
: "${CMDSUGGEST_DIM:=$'\e[2m'}"
: "${CMDSUGGEST_RESET:=$'\e[0m'}"
: "${CMDSUGGEST_DELAY:=0.02}"

_CMDSUGGEST_GHOST=""   # ghost tail currently offered (text after the cursor)
_CMDSUGGEST_ON=1
_CMDSUGGEST_SEQ=0      # keystroke counter; a painter only paints if it is current
_CMDSUGGEST_TOK="${XDG_RUNTIME_DIR:-${TMPDIR:-/tmp}}/cmdsuggest.$$"

# A pipe nobody writes to: `read -t` on it is a builtin sleep, so the painter
# forks no `sleep` process. Opened once per shell.
if [[ -z "$_CMDSUGGEST_SLEEP_FD" ]]; then
  # Braces matter: a bare `exec ... 2>/dev/null` would keep stderr pointed at
  # /dev/null for the whole shell, and readline draws on stderr.
  { exec {_CMDSUGGEST_SLEEP_FD}<> <(:); } 2>/dev/null || _CMDSUGGEST_SLEEP_FD=""
fi

_cmdsuggest_sleep() {
  if [[ -n "$_CMDSUGGEST_SLEEP_FD" ]]; then
    read -r -t "$CMDSUGGEST_DELAY" -u "$_CMDSUGGEST_SLEEP_FD" _
  else
    sleep "$CMDSUGGEST_DELAY"
  fi
}

# Invalidate any pending painter. What is already on screen is wiped by the
# redraw readline does after every bind -x call.
_cmdsuggest_clear() {
  _CMDSUGGEST_GHOST=""
  printf '%s' "$(( ++_CMDSUGGEST_SEQ ))" > "$_CMDSUGGEST_TOK"
}

# Work out the ghost for READLINE_LINE and schedule it to be painted.
_cmdsuggest_paint() {
  _cmdsuggest_clear
  (( _CMDSUGGEST_ON )) || return

  local line="$READLINE_LINE"
  # Only with the cursor at the end of a non-empty line.
  [[ -n "$line" && "$READLINE_POINT" -eq "${#line}" ]] || return

  local full
  full="$("$CMDSUGGEST_BIN" --complete -- "$line" 2>/dev/null)"
  full="${full%%$'\n'*}"
  [[ -n "$full" && "$full" == "$line"* && "$full" != "$line" ]] || return

  # Slice by length, not ${full#$line}: the line may contain glob chars.
  _CMDSUGGEST_GHOST="${full:${#line}}"

  # Detached ( { } & ) so bash prints no job notices. \e7/\e8 save and
  # restore the cursor, so readline's idea of it stays right.
  local tok="$_CMDSUGGEST_SEQ"
  ( {
      _cmdsuggest_sleep
      [[ "$(<"$_CMDSUGGEST_TOK")" == "$tok" ]] || exit
      printf '\e7%s%s%s\e8' "$CMDSUGGEST_DIM" "$_CMDSUGGEST_GHOST" \
        "$CMDSUGGEST_RESET" > /dev/tty
    } 2>/dev/null & )
}

# Insert one character at the cursor. Bound to every printable key; takes the
# char as a hex code so no shell quoting is involved (backtick, $, quotes).
_cmdsuggest_insert() {
  local c
  printf -v c "\\x$1"
  READLINE_LINE="${READLINE_LINE:0:READLINE_POINT}${c}${READLINE_LINE:READLINE_POINT}"
  (( READLINE_POINT++ ))
  _cmdsuggest_paint
}

# Delete the char before the cursor.
_cmdsuggest_backspace() {
  if (( READLINE_POINT > 0 )); then
    READLINE_LINE="${READLINE_LINE:0:READLINE_POINT-1}${READLINE_LINE:READLINE_POINT}"
    (( READLINE_POINT-- ))
  fi
  _cmdsuggest_paint
}

# Take the ghost into the line. Returns 1 when there is none.
_cmdsuggest_take() {
  [[ -n "$_CMDSUGGEST_GHOST" && "$READLINE_POINT" -eq "${#READLINE_LINE}" ]] || return 1
  READLINE_LINE+="$_CMDSUGGEST_GHOST"
  READLINE_POINT=${#READLINE_LINE}
  _cmdsuggest_clear
}

# Right arrow / Ctrl-F: accept, or move one char right.
_cmdsuggest_accept() {
  _cmdsuggest_take && return
  _cmdsuggest_clear
  (( READLINE_POINT < ${#READLINE_LINE} )) && (( READLINE_POINT++ ))
}

# End / Ctrl-E: accept, or jump to end of line (and offer a ghost there).
_cmdsuggest_end() {
  _cmdsuggest_take && return
  READLINE_POINT=${#READLINE_LINE}
  _cmdsuggest_paint
}

cmdsuggest_inline_on()  { _CMDSUGGEST_ON=1; }
cmdsuggest_inline_off() { _cmdsuggest_clear; _CMDSUGGEST_ON=0; }

# --- Bindings -------------------------------------------------------------

# Every printable ASCII code (32..126) goes to the insert handler, so we run on
# every keystroke.
_cmdsuggest_bind_printables() {
  local i hex ch key
  for (( i = 32; i <= 126; i++ )); do
    printf -v hex '%x' "$i"
    printf -v ch "\\x$hex"
    # Only the readline keyseq needs escaping; the command gets the hex code.
    case "$ch" in
      '"') key='\"' ;;
      '\') key='\\' ;;
      *)   key="$ch" ;;
    esac
    bind -x "\"$key\": _cmdsuggest_insert $hex"
  done
}

# Keys that run a readline function must drop the ghost first, or it lingers
# (after Enter it would look like the full suggestion ran). Each key becomes a
# macro: clear (a bind -x, so readline redraws), then the original function via
# a private \C-x\C-_<id> keyseq.
_cmdsuggest_bind_clearing() {
  bind -x '"\C-x\C-_c": _cmdsuggest_clear'
  # Single-char ids ('c' is taken by clear): a multi-char id like 10 would make
  # \C-x\C-_1 a prefix of \C-x\C-_10 and stall readline on keyseq-timeout.
  local ids=0123456789abdefghijklmnopq n=0 id spec key func
  for spec in \
    '\C-m accept-line' '\C-j accept-line' \
    '\e[A previous-history' '\eOA previous-history' '\C-p previous-history' \
    '\e[B next-history' '\eOB next-history' '\C-n next-history' \
    '\e[D backward-char' '\eOD backward-char' '\C-b backward-char' \
    '\e[H beginning-of-line' '\eOH beginning-of-line' '\C-a beginning-of-line' \
    '\eb backward-word' '\ef forward-word' \
    '\C-u unix-line-discard' '\C-w unix-word-rubout' '\C-k kill-line' \
    '\e[3~ delete-char' '\C-y yank' '\C-r reverse-search-history' \
    '\e[200~ bracketed-paste-begin'; do
    key="${spec% *}" func="${spec#* }" id="${ids:n++:1}"
    bind "\"\\C-x\\C-_$id\": $func"
    bind "\"$key\": \"\\C-x\\C-_c\\C-x\\C-_$id\""
  done
}

_cmdsuggest_init() {
  # Otherwise readline rebinds the tty erase/kill/werase keys (Backspace,
  # Ctrl-U, Ctrl-W) at every prompt and our bindings for them are lost.
  bind 'set bind-tty-special-chars off'
  _cmdsuggest_bind_printables
  _cmdsuggest_bind_clearing
  bind -x '"\C-?": _cmdsuggest_backspace'   # Backspace
  bind -x '"\C-h": _cmdsuggest_backspace'   # Backspace (alt)
  bind -x '"\e[C": _cmdsuggest_accept'      # Right arrow
  bind -x '"\eOC": _cmdsuggest_accept'      # Right arrow (app mode)
  bind -x '"\C-f": _cmdsuggest_accept'
  bind -x '"\e[F": _cmdsuggest_end'         # End
  bind -x '"\eOF": _cmdsuggest_end'         # End (app mode)
  bind -x '"\C-e": _cmdsuggest_end'

  # Remove the token file on exit, keeping any EXIT trap already set.
  local prev
  eval "set -- $(trap -p EXIT)"
  prev="${3:-}"
  trap "rm -f -- '$_CMDSUGGEST_TOK'${prev:+; $prev}" EXIT
}

# Only interactive shells have a line editor. Not `return`: under
# eval "$(cmdsuggest init bash)" in ~/.bashrc that would end ~/.bashrc.
[[ $- == *i* ]] && _cmdsuggest_init 2>/dev/null
