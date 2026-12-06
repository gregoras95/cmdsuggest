# cmdsuggest — bash widget
#
# Bind a key to pull command suggestions based on your history + current
# directory, using the current line as a prefix filter. The chosen suggestion is
# placed on the command line; it is NOT executed — press Enter yourself.
#
# Install: eval "$(cmdsuggest init bash --picker)" in ~/.bashrc, or source
# this file directly, e.g.
#   source /path/to/cmdsuggest.bash
# Optionally set CMDSUGGEST_BIN to the binary path (defaults to `cmdsuggest`
# on PATH).

: "${CMDSUGGEST_BIN:=cmdsuggest}"

# Accept the single top suggestion for the current line.
_cmdsuggest_widget_accept() {
  local suggestion
  suggestion="$("${CMDSUGGEST_BIN}" --histfile "${HISTFILE:-}" --log "${_CMDSUGGEST_LOGFILE:-${CMDSUGGEST_LOG:-}}" \
    --ignore "${CMDSUGGEST_IGNORE:-}" --limit 1 -- "$READLINE_LINE" 2>/dev/null | head -n1)"
  if [[ -n "$suggestion" ]]; then
    READLINE_LINE="$suggestion"
    READLINE_POINT=${#READLINE_LINE}
  fi
}

# fzf picker over the full suggestion list.
_cmdsuggest_widget_pick() {
  command -v fzf >/dev/null 2>&1 || return
  local suggestion
  suggestion="$("${CMDSUGGEST_BIN}" --histfile "${HISTFILE:-}" --log "${_CMDSUGGEST_LOGFILE:-${CMDSUGGEST_LOG:-}}" \
    --ignore "${CMDSUGGEST_IGNORE:-}" --limit 30 -- "$READLINE_LINE" 2>/dev/null \
    | fzf --height=40% --reverse --prompt='cmd> ' --query="$READLINE_LINE")"
  if [[ -n "$suggestion" ]]; then
    READLINE_LINE="$suggestion"
    READLINE_POINT=${#READLINE_LINE}
  fi
}

# Default bindings: Ctrl-Space = accept top, Ctrl-G = fzf picker.
bind -x '"\C- ": _cmdsuggest_widget_accept' 2>/dev/null
bind -x '"\C-g": _cmdsuggest_widget_pick'   2>/dev/null
