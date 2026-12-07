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
# How it works: `cmdsuggest edit` is a line editor. It edits the line itself
# and redraws only what changed, plus the ghost, so the cursor never jumps.
# Bash starts it when the prompt is drawn: the prompt carries a hidden
# status request (\e[5n), the terminal answers \e[0n, and that key is bound
# to run it. When it is done (Enter, Ctrl-C, or a key it leaves to readline,
# like Tab or Ctrl-R) it hands the line back to readline with what to do next.

: "${CMDSUGGEST_BIN:=cmdsuggest}"
: "${CMDSUGGEST_DIM:=$'\e[2m'}"
_CMDSUGGEST_LOGFILE="${CMDSUGGEST_LOG:-${XDG_DATA_HOME:-$HOME/.local/share}/cmdsuggest/log}"

_CMDSUGGEST_ON=1
_CMDSUGGEST_HISTNUM="" # history number of the last command logged
_CMDSUGGEST_PWD=""     # $PWD at the last prompt, where the next command runs
_CMDSUGGEST_PENDING="" # keys typed after Enter, for the next prompt (hex)
_CMDSUGGEST_ORIG=""    # PS1 as set by you or your prompt tool

_cmdsuggest_ret() { return "$1"; }

# Run the editor on the line readline has, then tell readline what to do
# next by rebinding \e[9002~, which runs right after this.
_cmdsuggest_edit() {
  local out st pt mac pend again=
  [[ ${_CMDSUGGEST_TABLINE+set} && $READLINE_LINE == "$_CMDSUGGEST_TABLINE" ]] && again=--tab-again
  unset _CMDSUGGEST_TABLINE
  out=$(builtin fc -lnr -1000 2>/dev/null | "$CMDSUGGEST_BIN" edit \
    --prompt "$_CMDSUGGEST_PS" --line "$READLINE_LINE" --point "$READLINE_POINT" \
    --histfile "${HISTFILE:-}" --log "$_CMDSUGGEST_LOGFILE" \
    --ignore "${CMDSUGGEST_IGNORE-}" --cols "${COLUMNS:-80}" \
    --dim "$CMDSUGGEST_DIM" --pending "$_CMDSUGGEST_PENDING" --pid "$$" $again 2>/dev/null; printf x)
  out=${out%x}
  _CMDSUGGEST_PENDING=
  st=${out%%$'\n'*}; out=${out#*$'\n'}
  pt=${out%%$'\n'*}; out=${out#*$'\n'}
  mac=${out%%$'\n'*}; out=${out#*$'\n'}
  pend=${out%%$'\n'*}; out=${out#*$'\n'}
  case $st in
    accept|cancel|cancelnow|macro) ;;
    *) bind '"\e[9002~": set-mark'; return ;;   # failed: plain readline
  esac
  [[ $pt =~ ^[0-9]+$ ]] || pt=${#out}
  READLINE_LINE=$out
  READLINE_POINT=$pt
  [[ $pend =~ ^[0-9a-f]+$ ]] && _CMDSUGGEST_PENDING=$pend
  case $st in
    accept) bind '"\e[9002~": accept-line' ;;
    # The editor started `cmdsuggest sigint`, which interrupts this shell
    # once readline waits for a key again, as a real Ctrl-C would ($? 130).
    cancel) bind '"\e[9002~": set-mark' ;;
    cancelnow)
      READLINE_LINE= READLINE_POINT=0
      bind '"\e[9002~": set-mark'
      kill -INT $$ ;;
    macro)
      if [[ -z $mac ]]; then
        bind '"\e[9002~": set-mark'
      else
        [[ $mac == '\011'* ]] && _CMDSUGGEST_TABLINE=$READLINE_LINE
        bind "\"\\e[9002~\": \"$mac\""
      fi ;;
  esac
}

# Prompt hook, run last: put the request that starts the editor in front of
# the prompt. It sits before a newline hidden in an escape string, so
# readline prints it only when it draws the whole prompt, not on redraws.
_cmdsuggest_prompt() {
  local s=$?
  [[ $PS1 == '${_CMDSUGGEST_PS1}' ]] || _CMDSUGGEST_ORIG=$PS1
  if (( _CMDSUGGEST_ON )) && [[ -o emacs && ${TERM:-dumb} != dumb ]]; then
    _cmdsuggest_ret "$s"
    _CMDSUGGEST_PS=${_CMDSUGGEST_ORIG@P}
    _CMDSUGGEST_PS1=$'\001\e[5n\e^\002\n\001\e\\\002'"$_CMDSUGGEST_PS"
    PS1='${_CMDSUGGEST_PS1}'
  else
    PS1=$_CMDSUGGEST_ORIG
  fi
  return "$s"
}

cmdsuggest_inline_on()  { _CMDSUGGEST_ON=1; }
cmdsuggest_inline_off() {
  _CMDSUGGEST_ON=0
  [[ $PS1 == '${_CMDSUGGEST_PS1}' ]] && PS1=$_CMDSUGGEST_ORIG
}

# Prompt hook: append this session's history to $HISTFILE, and log the command that just ran.
_cmdsuggest_precmd() {
  local s=$?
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

# Run _cmdsuggest_precmd first at every prompt and _cmdsuggest_prompt last
# (both pass $? on unchanged).
_cmdsuggest_hook_prompt() {
  if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
    [[ " ${PROMPT_COMMAND[*]} " == *" _cmdsuggest_precmd "* ]] ||
      PROMPT_COMMAND=(_cmdsuggest_precmd "${PROMPT_COMMAND[@]}" _cmdsuggest_prompt)
  else
    [[ "$PROMPT_COMMAND" == *_cmdsuggest_precmd* ]] ||
      PROMPT_COMMAND="_cmdsuggest_precmd${PROMPT_COMMAND:+; $PROMPT_COMMAND}; _cmdsuggest_prompt"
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
  bind -x '"\e[9001~": _cmdsuggest_edit'
  bind '"\e[0n": "\e[9001~\e[9002~"'
  bind '"\e[9002~": set-mark'
  _cmdsuggest_hook_prompt
  _cmdsuggest_init_log
}

# Only interactive shells have a line editor. Not `return`: under
# eval "$(cmdsuggest init bash)" in ~/.bashrc that would end ~/.bashrc.
[[ $- == *i* ]] && _cmdsuggest_init 2>/dev/null
