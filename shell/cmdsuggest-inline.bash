# cmdsuggest — inline ghost-text suggestions for plain bash (no ble.sh)
#
# Shows a dimmed suggestion after the cursor as you type. Right-arrow, End,
# Ctrl-E or Ctrl-F accepts it; Alt-F or Ctrl-Right accepts one word. Nothing
# runs until you press Enter.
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
#   CMDSUGGEST_IGNORE colon-separated globs never suggested, like HISTIGNORE
#                     (e.g. '*TOKEN=*:*password*')
#   CMDSUGGEST_LOG    run log: where, with what exit status, each command ran
#                     (default ~/.local/share/cmdsuggest/log)
#   CMDSUGGEST_RECORD 0 = do not write the run log
#
# At each prompt the history is appended to $HISTFILE (history -a), so
# commands from this session are suggested at once, and the command is added
# to the run log. Commands run in the current directory rank first; commands
# that never succeeded are not suggested.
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
# Limits: a ghost that would run past the screen edge is cut off there. Keys
# you bound to a macro or with bind -x (fzf's Ctrl-R, for one) do not drop the
# ghost first. Repeats skipped by HISTCONTROL=ignoredups are not logged.

: "${CMDSUGGEST_BIN:=cmdsuggest}"
: "${CMDSUGGEST_DIM:=$'\e[2m'}"
: "${CMDSUGGEST_RESET:=$'\e[0m'}"
: "${CMDSUGGEST_DELAY:=0.02}"
_CMDSUGGEST_LOGFILE="${CMDSUGGEST_LOG:-${XDG_DATA_HOME:-$HOME/.local/share}/cmdsuggest/log}"

_CMDSUGGEST_GHOST=""   # ghost tail currently offered (text after the cursor)
_CMDSUGGEST_ON=1
_CMDSUGGEST_SEQ=0      # keystroke counter; a painter only paints if it is current
_CMDSUGGEST_TOK="${XDG_RUNTIME_DIR:-${TMPDIR:-/tmp}}/cmdsuggest.$$"
_CMDSUGGEST_HISTNUM="" # history number of the last command logged
_CMDSUGGEST_PWD=""     # $PWD at the last prompt, where the next command runs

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

# Invalidate any pending painter.
_cmdsuggest_bump() {
  printf '%s' "$(( ++_CMDSUGGEST_SEQ ))" > "$_CMDSUGGEST_TOK"
}

# Drop the ghost. What is already on screen is wiped by the redraw readline
# does after every bind -x call.
_cmdsuggest_clear() {
  _CMDSUGGEST_GHOST=""
  _cmdsuggest_bump
}

# Schedule _CMDSUGGEST_GHOST to be painted after the cursor.
_cmdsuggest_show() {
  # Detached ( { } & ) so bash prints no job notices. \e7/\e8 save and
  # restore the cursor, so readline's idea of it stays right; \e[?7l turns
  # autowrap off so a long ghost is cut at the screen edge instead of
  # wrapping onto a row readline does not know about.
  local tok="$_CMDSUGGEST_SEQ"
  ( {
      _cmdsuggest_sleep
      [[ "$(<"$_CMDSUGGEST_TOK")" == "$tok" ]] || exit
      printf '\e7\e[?7l%s%s%s\e[?7h\e8' "$CMDSUGGEST_DIM" "$_CMDSUGGEST_GHOST" \
        "$CMDSUGGEST_RESET" > /dev/tty
      # Mark it painted, for _cmdsuggest_sigint.
      printf '%s p' "$tok" > "$_CMDSUGGEST_TOK"
    } 2>/dev/null & )
}

# Work out the ghost for READLINE_LINE and schedule it to be painted.
_cmdsuggest_paint() {
  _cmdsuggest_clear
  (( _CMDSUGGEST_ON )) || return

  local line="$READLINE_LINE"
  # Only with the cursor at the end of a non-empty line.
  [[ -n "$line" && "$READLINE_POINT" -eq "${#line}" ]] || return

  local full
  full="$("$CMDSUGGEST_BIN" --histfile "${HISTFILE:-}" --log "$_CMDSUGGEST_LOGFILE" \
    --ignore "${CMDSUGGEST_IGNORE:-}" --complete -- "$line" 2>/dev/null)"
  full="${full%%$'\n'*}"
  [[ -n "$full" && "$full" == "$line"* && "$full" != "$line" ]] || return

  # Slice by length, not ${full#$line}: the line may contain glob chars.
  _CMDSUGGEST_GHOST="${full:${#line}}"
  _cmdsuggest_show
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

# Index just past the next word of $1 from $2 (readline's forward-word).
_cmdsuggest_word_end() {
  local l="$1" p="$2"
  while (( p < ${#l} )) && [[ "${l:p:1}" != [[:alnum:]] ]]; do (( p++ )); done
  while (( p < ${#l} )) && [[ "${l:p:1}" == [[:alnum:]] ]]; do (( p++ )); done
  _CMDSUGGEST_WORD_END=$p
}

# Alt-F / Ctrl-Right: accept the ghost up to the end of its next word, or move
# forward one word.
_cmdsuggest_accept_word() {
  if [[ -n "$_CMDSUGGEST_GHOST" && "$READLINE_POINT" -eq "${#READLINE_LINE}" ]]; then
    local l="$READLINE_LINE$_CMDSUGGEST_GHOST"
    _cmdsuggest_word_end "$l" "$READLINE_POINT"
    READLINE_LINE="${l:0:_CMDSUGGEST_WORD_END}"
    READLINE_POINT=$_CMDSUGGEST_WORD_END
    _cmdsuggest_bump
    # The rest of the same suggestion stays offered; no need to ask again.
    _CMDSUGGEST_GHOST="${l:_CMDSUGGEST_WORD_END}"
    [[ -n "$_CMDSUGGEST_GHOST" ]] && _cmdsuggest_show
    return 0
  fi
  _cmdsuggest_clear
  _cmdsuggest_word_end "$READLINE_LINE" "$READLINE_POINT"
  READLINE_POINT=$_CMDSUGGEST_WORD_END
}

# Prompt hook: drop any ghost still pending (a Ctrl-C'd line), append this
# session's history to $HISTFILE, and log the command that just ran.
_cmdsuggest_precmd() {
  local s=$?
  _cmdsuggest_clear
  builtin history -a 2>/dev/null
  if [[ "${CMDSUGGEST_RECORD:-1}" != 0 ]]; then
    local h
    h="$(HISTTIMEFORMAT='' builtin history 1 2>/dev/null)"
    if [[ "$h" =~ ^[[:space:]]*([0-9]+)[*]?[[:space:]]+(.*)$ ]]; then
      local n="${BASH_REMATCH[1]}" cmd="${BASH_REMATCH[2]}"
      # Same number: nothing new ran (empty line, or a space-prefixed or
      # ignored command). The first prompt only notes where history ends.
      if [[ -n "$_CMDSUGGEST_HISTNUM" && "$n" != "$_CMDSUGGEST_HISTNUM" \
            && "$cmd" != *$'\n'* ]]; then
        # The directory it ran in, not where it left us (cd).
        printf '%s\t%s\t%s\t%s\n' "$EPOCHSECONDS" "$s" "${_CMDSUGGEST_PWD:-$PWD}" "$cmd" \
          >> "$_CMDSUGGEST_LOGFILE" 2>/dev/null
      fi
      _CMDSUGGEST_HISTNUM=$n
    fi
  fi
  _CMDSUGGEST_PWD=$PWD
  return "$s"
}

# Ctrl-C at the prompt: readline moves to a new line and the ghost would stay
# on the abandoned one. The painter saved the cursor (\e7) at the end of the
# typed text, so go back there and erase the ghost, keeping the ^C.
_cmdsuggest_sigint() {
  [[ -n "$_CMDSUGGEST_GHOST" ]] || return 0
  [[ "$(<"$_CMDSUGGEST_TOK")" == "$_CMDSUGGEST_SEQ p" ]] 2>/dev/null || return 0
  printf '\e8^C\e[K' > /dev/tty 2>/dev/null
  _cmdsuggest_clear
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
# macro: clear (a bind -x, so readline redraws), then the function the key had
# (the default below unless you rebound it) via a private \C-x\C-_<id> keyseq.
# Keys bound to a macro or a shell command are left alone.
_cmdsuggest_bind_clearing() {
  bind -x '"\C-x\C-_c": _cmdsuggest_clear'
  # Lines look like "\C-m": accept-line (bind -p, bind -s) or
  # "\C-r" "cmd" (bind -X); the key is the first quoted string.
  local ln re='^"(([^"\\]|\\.)*)"[: ]+(.*)$'
  local -A cur=() custom=()
  while IFS= read -r ln; do
    [[ "$ln" =~ $re ]] && cur["${BASH_REMATCH[1]}"]="${BASH_REMATCH[3]}"
  done <<< "$(bind -p 2>/dev/null)"
  while IFS= read -r ln; do
    [[ "$ln" =~ $re ]] && custom["${BASH_REMATCH[1]}"]=1
  done <<< "$(bind -s 2>/dev/null; bind -X 2>/dev/null)"

  # Single-char ids ('c' is taken by clear): a multi-char id like 10 would make
  # \C-x\C-_1 a prefix of \C-x\C-_10 and stall readline on keyseq-timeout.
  local ids=0123456789abdefghijklmnopq n=0 id spec key func
  for spec in \
    '\C-m accept-line' '\C-j accept-line' '\C-i complete' \
    '\e[A previous-history' '\eOA previous-history' '\C-p previous-history' \
    '\e[B next-history' '\eOB next-history' '\C-n next-history' \
    '\e[D backward-char' '\eOD backward-char' '\C-b backward-char' \
    '\e[H beginning-of-line' '\eOH beginning-of-line' '\C-a beginning-of-line' \
    '\eb backward-word' \
    '\C-u unix-line-discard' '\C-w unix-word-rubout' '\C-k kill-line' \
    '\e[3~ delete-char' '\C-y yank' '\C-r reverse-search-history' \
    '\e[200~ bracketed-paste-begin'; do
    key="${spec% *}" func="${spec#* }"
    [[ -n "${custom[$key]}" ]] && continue
    [[ -n "${cur[$key]}" ]] && func="${cur[$key]}"
    id="${ids:n++:1}"
    bind "\"\\C-x\\C-_$id\": $func"
    bind "\"$key\": \"\\C-x\\C-_c\\C-x\\C-_$id\""
  done
}

# Run _cmdsuggest_precmd first at every prompt (it passes $? on unchanged).
_cmdsuggest_hook_prompt() {
  if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
    [[ " ${PROMPT_COMMAND[*]} " == *" _cmdsuggest_precmd "* ]] ||
      PROMPT_COMMAND=(_cmdsuggest_precmd "${PROMPT_COMMAND[@]}")
  else
    [[ "$PROMPT_COMMAND" == *_cmdsuggest_precmd* ]] ||
      PROMPT_COMMAND="_cmdsuggest_precmd${PROMPT_COMMAND:+; $PROMPT_COMMAND}"
  fi
}

# Create the run log private to you, and keep it small: past ~4MB keep the
# newest 20000 lines (the binary reads only the last 1MB anyway).
_cmdsuggest_init_log() {
  [[ "${CMDSUGGEST_RECORD:-1}" != 0 ]] || return 0
  local f="$_CMDSUGGEST_LOGFILE"
  ( umask 077
    mkdir -p -- "${f%/*}" && { [[ -e "$f" ]] || : > "$f"; } || exit
    if [[ -n "$(find "$f" -size +4096k 2>/dev/null)" ]]; then
      tail -n 20000 -- "$f" > "$f.$$" && mv -f -- "$f.$$" "$f"
    fi
  ) 2>/dev/null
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
  bind -x '"\ef": _cmdsuggest_accept_word'     # Alt-F
  bind -x '"\e[1;5C": _cmdsuggest_accept_word' # Ctrl-Right
  _cmdsuggest_hook_prompt
  _cmdsuggest_init_log

  # Remove the token file on exit, keeping any EXIT trap already set.
  local prev
  eval "set -- $(trap -p EXIT)"
  prev="${3:-}"
  [[ "$prev" == *"$_CMDSUGGEST_TOK"* ]] ||
    trap "rm -f -- '$_CMDSUGGEST_TOK'${prev:+; $prev}" EXIT
  eval "set -- $(trap -p INT)"
  prev="${3:-}"
  [[ "$prev" == *_cmdsuggest_sigint* ]] ||
    trap "_cmdsuggest_sigint${prev:+; $prev}" INT
}

# Only interactive shells have a line editor. Not `return`: under
# eval "$(cmdsuggest init bash)" in ~/.bashrc that would end ~/.bashrc.
[[ $- == *i* ]] && _cmdsuggest_init 2>/dev/null
