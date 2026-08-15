# cmdsuggest — zsh widget
#
# Bind a key to pull command suggestions based on your history + current
# directory, using the current buffer as a prefix filter. The top suggestion is
# placed on the command line; it is NOT executed — press Enter yourself.
#
# Install: source this file from ~/.zshrc, e.g.
#   source /path/to/cmdsuggest.zsh
# Optionally set CMDSUGGEST_BIN to the binary path (defaults to `cmdsuggest`
# found on PATH).

: ${CMDSUGGEST_BIN:=cmdsuggest}

_cmdsuggest_widget() {
  local suggestion
  # Use whatever is already typed as the prefix filter.
  suggestion="$("${CMDSUGGEST_BIN}" --limit 1 -- "$BUFFER" 2>/dev/null | head -n1)"
  if [[ -n "$suggestion" ]]; then
    BUFFER="$suggestion"
    CURSOR=${#BUFFER}   # move cursor to end
    zle redisplay
  fi
}
zle -N _cmdsuggest_widget

# If fzf is available, offer a picker over the full list on a second binding.
_cmdsuggest_pick() {
  command -v fzf >/dev/null 2>&1 || return
  local suggestion
  suggestion="$("${CMDSUGGEST_BIN}" --limit 30 -- "$BUFFER" 2>/dev/null \
    | fzf --height=40% --reverse --prompt='cmd> ' --query="$BUFFER")"
  if [[ -n "$suggestion" ]]; then
    BUFFER="$suggestion"
    CURSOR=${#BUFFER}
    zle redisplay
  fi
}
zle -N _cmdsuggest_pick

# Default bindings: Ctrl-Space = accept top suggestion, Ctrl-G = fzf picker.
# Override by rebinding after sourcing.
bindkey '^ '  _cmdsuggest_widget
bindkey '^g'  _cmdsuggest_pick
