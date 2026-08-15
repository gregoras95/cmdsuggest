# cmdsuggest — inline ghost-text suggestions for zsh
#
# Shows a dimmed suggestion after your cursor as you type, like
# zsh-autosuggestions, but ranked by cmdsuggest (history frequency/recency +
# directory context). Accept the whole suggestion with Right-arrow or End;
# accept one word with Alt-f. Nothing runs until you press Enter.
#
# Install (in ~/.zshrc):
#   source /path/to/cmdsuggest-inline.zsh
# Optional:
#   CMDSUGGEST_BIN=/abs/path/cmdsuggest   # default: `cmdsuggest` on PATH
#
# Do NOT source this together with zsh-autosuggestions — they both drive
# POSTDISPLAY and will fight.

: ${CMDSUGGEST_BIN:=cmdsuggest}

# Style of the ghost text. fg=8 is the "bright black"/grey slot in most themes.
: ${CMDSUGGEST_HIGHLIGHT:=fg=8}

typeset -g _CMDSUGGEST_SUGGESTION=""

# Compute the suggestion for the current buffer and stash the *tail* (the part
# after what you've typed) in POSTDISPLAY, dimmed.
_cmdsuggest_fetch() {
  # Only suggest when the cursor is at the end of a non-empty line; otherwise a
  # ghost tail in the middle of editing is just noise.
  if [[ -z "$BUFFER" || $CURSOR -ne ${#BUFFER} ]]; then
    _cmdsuggest_clear
    return
  fi

  local full
  full="$("${CMDSUGGEST_BIN}" --complete -- "$BUFFER" 2>/dev/null | head -n1)"

  if [[ -n "$full" && "$full" == "$BUFFER"* && "$full" != "$BUFFER" ]]; then
    _CMDSUGGEST_SUGGESTION="$full"
    # POSTDISPLAY is the text shown after the cursor without being part of BUFFER.
    POSTDISPLAY="${full#$BUFFER}"
    # Dim it.
    region_highlight=("${#BUFFER} ${#full} ${CMDSUGGEST_HIGHLIGHT}")
  else
    _cmdsuggest_clear
  fi
}

_cmdsuggest_clear() {
  _CMDSUGGEST_SUGGESTION=""
  POSTDISPLAY=""
  region_highlight=()
}

# Recompute on every redraw (i.e. every keystroke). This is the hook
# zsh-autosuggestions uses too.
_cmdsuggest_redraw() { _cmdsuggest_fetch }
autoload -Uz add-zle-hook-widget 2>/dev/null
if (( $+functions[add-zle-hook-widget] )); then
  add-zle-hook-widget line-pre-redraw _cmdsuggest_redraw
else
  # Fallback for very old zsh: wrap the redraw widget manually.
  zle -N zle-line-pre-redraw _cmdsuggest_redraw
fi

# --- Acceptance widgets ---------------------------------------------------

# Accept the whole suggestion.
_cmdsuggest_accept() {
  if [[ -n "$_CMDSUGGEST_SUGGESTION" ]]; then
    BUFFER="$_CMDSUGGEST_SUGGESTION"
    CURSOR=${#BUFFER}
    _cmdsuggest_clear
  else
    # No suggestion: fall back to normal cursor-right / end-of-line.
    zle forward-char 2>/dev/null || true
  fi
}
zle -N _cmdsuggest_accept

# Accept only the next word of the suggestion (leave the rest as ghost).
_cmdsuggest_accept_word() {
  if [[ -n "$_CMDSUGGEST_SUGGESTION" ]]; then
    local tail="${_CMDSUGGEST_SUGGESTION#$BUFFER}"
    # Grab leading spaces + one word.
    local word="${tail%%[^[:space:]]*}"          # leading whitespace
    local rest="${tail#$word}"                    # after that whitespace
    word+="${rest%%[[:space:]]*}"                 # + first word
    BUFFER="$BUFFER$word"
    CURSOR=${#BUFFER}
    # Redraw hook will recompute the remaining ghost.
  else
    zle forward-word 2>/dev/null || true
  fi
}
zle -N _cmdsuggest_accept_word

# Bindings: Right-arrow and End accept all; Alt-f accepts a word.
bindkey '^[[C' _cmdsuggest_accept        # Right arrow
bindkey '^[OC' _cmdsuggest_accept        # Right arrow (application mode)
bindkey '^[[F' _cmdsuggest_accept        # End
bindkey '^[OF' _cmdsuggest_accept        # End (application mode)
bindkey '^[f'  _cmdsuggest_accept_word   # Alt-f
