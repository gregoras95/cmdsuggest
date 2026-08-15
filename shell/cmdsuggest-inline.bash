# cmdsuggest — inline ghost-text suggestions for bash (raw ANSI, no ble.sh)
#
# Paints a dimmed suggestion after the cursor as you type, accepted with
# Right-arrow or End. Nothing runs until you press Enter.
#
# HONEST LIMITATIONS (bash readline has no ghost-text region — see README):
#   * May flicker on fast typing.
#   * Assumes the input stays on ONE screen row (long lines that wrap, or
#     multiline commands, will misplace the ghost).
#   * Can conflict with other tools that repaint the prompt (ble.sh, powerline
#     with async segments, etc). If it misbehaves, prefer the ble.sh variant.
#
# Install (in ~/.bashrc), requires bash 4.3+:
#   source /path/to/cmdsuggest-inline.bash
# Optional:
#   CMDSUGGEST_BIN=/abs/path/cmdsuggest
#
# Toggle at runtime:  cmdsuggest_inline_off / cmdsuggest_inline_on

: "${CMDSUGGEST_BIN:=cmdsuggest}"
# ANSI: dim on / reset. \e[2m = faint. Change to \e[90m for grey if your
# terminal ignores faint.
: "${CMDSUGGEST_DIM:=$'\e[2m'}"
: "${CMDSUGGEST_RESET:=$'\e[0m'}"

_CMDSUGGEST_GHOST=""   # current ghost tail (text after the cursor)
_CMDSUGGEST_ON=1

# Erase from the cursor to end of line (clears a previously painted ghost).
_cmdsuggest_erase_tail() { printf '\e[K'; }

# Paint the ghost tail for the current READLINE_LINE, then park the cursor back
# where the user is typing. Called after every self-insert.
_cmdsuggest_paint() {
  (( _CMDSUGGEST_ON )) || return

  local line="$READLINE_LINE"
  # Only when cursor is at end of a non-empty line.
  if [[ -z "$line" || "$READLINE_POINT" -ne "${#line}" ]]; then
    _CMDSUGGEST_GHOST=""
    _cmdsuggest_erase_tail
    return
  fi

  local full
  full="$("${CMDSUGGEST_BIN}" --complete -- "$line" 2>/dev/null | head -n1)"

  if [[ -n "$full" && "$full" == "$line"* && "$full" != "$line" ]]; then
    _CMDSUGGEST_GHOST="${full#$line}"
    # Erase any stale tail, print the dim ghost, then step the cursor back over
    # the ghost so the next character the user types lands correctly.
    _cmdsuggest_erase_tail
    printf '%s%s%s' "$CMDSUGGEST_DIM" "$_CMDSUGGEST_GHOST" "$CMDSUGGEST_RESET"
    printf '\e[%dD' "${#_CMDSUGGEST_GHOST}"
  else
    _CMDSUGGEST_GHOST=""
    _cmdsuggest_erase_tail
  fi
}

# Insert a literal character into the line at the cursor, then repaint. Bound to
# every printable key so we run after each keystroke.
_cmdsuggest_insert() {
  local c="$1"
  local left="${READLINE_LINE:0:$READLINE_POINT}"
  local right="${READLINE_LINE:$READLINE_POINT}"
  READLINE_LINE="${left}${c}${right}"
  (( READLINE_POINT++ ))
  # Echo the char ourselves (bind -x suppresses readline's own echo).
  printf '%s' "$c"
  _cmdsuggest_paint
}

# Backspace: delete char before cursor, repaint.
_cmdsuggest_backspace() {
  (( READLINE_POINT > 0 )) || { _cmdsuggest_paint; return; }
  local left="${READLINE_LINE:0:$((READLINE_POINT-1))}"
  local right="${READLINE_LINE:$READLINE_POINT}"
  READLINE_LINE="${left}${right}"
  (( READLINE_POINT-- ))
  # Move cursor back one and let paint's \e[K clear the rest.
  printf '\e[D'
  _cmdsuggest_paint
}

# Accept the whole ghost.
_cmdsuggest_accept() {
  if [[ -n "$_CMDSUGGEST_GHOST" && "$READLINE_POINT" -eq "${#READLINE_LINE}" ]]; then
    # Reprint the ghost solid (undim) so the terminal shows it committed, then
    # fold it into the buffer.
    printf '%s' "$_CMDSUGGEST_GHOST"
    READLINE_LINE="${READLINE_LINE}${_CMDSUGGEST_GHOST}"
    READLINE_POINT="${#READLINE_LINE}"
    _CMDSUGGEST_GHOST=""
  else
    # No ghost: behave like cursor-right.
    if (( READLINE_POINT < ${#READLINE_LINE} )); then
      printf '\e[C'
      (( READLINE_POINT++ ))
    fi
  fi
}

cmdsuggest_inline_on()  { _CMDSUGGEST_ON=1; }
cmdsuggest_inline_off() { _CMDSUGGEST_ON=0; _CMDSUGGEST_GHOST=""; }

# --- Bindings -------------------------------------------------------------
# Bind every printable ASCII code (32..126) to our insert handler. This is what
# lets us run on every keystroke, which bash otherwise won't give us.
_cmdsuggest_bind_printables() {
  local i c
  for (( i=32; i<=126; i++ )); do
    printf -v c '\\x%x' "$i"
    # shellcheck disable=SC2059
    local ch
    printf -v ch "$c"
    # Escape the char for the bind spec.
    case "$ch" in
      '"') bind -x '"\"": _cmdsuggest_insert "\""' 2>/dev/null ;;
      '\') bind -x '"\\": _cmdsuggest_insert "\\"' 2>/dev/null ;;
      *)   bind -x "\"$ch\": _cmdsuggest_insert \"$ch\"" 2>/dev/null ;;
    esac
  done
}

_cmdsuggest_bind_printables
bind -x '"\C-?": _cmdsuggest_backspace' 2>/dev/null   # Backspace
bind -x '"\C-h": _cmdsuggest_backspace' 2>/dev/null   # Backspace (alt)
bind -x '"\e[C": _cmdsuggest_accept'    2>/dev/null   # Right arrow
bind -x '"\eOC": _cmdsuggest_accept'    2>/dev/null   # Right arrow (app mode)
bind -x '"\e[F": _cmdsuggest_accept'    2>/dev/null   # End
bind -x '"\eOF": _cmdsuggest_accept'    2>/dev/null   # End (app mode)
