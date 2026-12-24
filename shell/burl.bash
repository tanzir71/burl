# Burl shell marks for bash 4.4 or later. Start with: bash --rcfile burl.bash -i
# Burl sets BURL_NONCE to a random value. Marks without it are ignored, so a file that is printed cannot fake one.
[ -n "$__burl_n" ] && return
[ -f /etc/bash.bashrc ] && . /etc/bash.bashrc
[ -f ~/.bashrc ] && . ~/.bashrc
__burl_n=$BURL_NONCE
# Only Burl's private input file beside this hook can be cleared at the prompt.
__burl_line=
if [[ -n ${BURL_LINE_FILE:-} && $BURL_LINE_FILE -ef ${BASH_SOURCE[0]%/*}/input ]]; then
  readonly __burl_line=$BURL_LINE_FILE
fi
__burl_host=${BURL_HOST_PATH:-}
unset BURL_NONCE BURL_HOST_PATH BURL_LINE_FILE
[ -z "$__burl_n" ] && return

__burl_mark() { printf '\e]%s;burl=%s\a' "$1" "$__burl_n"; }
__burl_esc() {
  local s=$1
  s=${s//\\/\\\\}
  s=${s//;/\\x3b}
  s=${s//$'\n'/\\x0a}
  printf '%s' "$s"
}
__burl_start() {
  local line
  line=$(HISTTIMEFORMAT= builtin history 1)
  line=${line#"${line%%[![:space:]]*}"}   # leading spaces
  line=${line#*[[:space:]]}               # the history number
  line=${line#"${line%%[![:space:]]*}"}
  if [[ $line == 'builtin source "$__burl_line"' && -s $__burl_line ]]; then
    IFS= read -rd '' line < "$__burl_line" || :
  fi
  __burl_mark "633;E;$(__burl_esc "$line")"
  __burl_mark "133;C"
}
__burl_first() {
  local code=$?
  if [ "${__burl_ran:-0}" = 1 ]; then
    __burl_mark "133;D;$code"
    __burl_ran=0
    if [[ -n $__burl_line && -s $__burl_line ]]; then : > "$__burl_line"; fi
  fi
  # Every command starts on an empty screen, so a block is simply what is on the live screen when D arrives.
  [ -z "$BURL_KEEP_PROMPT" ] && printf '\e[H\e[2J'
  local folder=$PWD
  case $__burl_host in
    git) folder=$(builtin pwd -W) ;;
    wsl) folder=$(/usr/bin/wslpath -w "$PWD") ;;
  esac
  __burl_mark "633;P;Cwd=$(__burl_esc "$folder")"
  return $code
}
__burl_last() {
  if [ -n "$BURL_KEEP_PROMPT" ]; then
    case $PS1 in *133\;A*) ;; *) PS1="\[\e]133;A;burl=$__burl_n\a\]$PS1\[\e]133;B;burl=$__burl_n\a\]" ;; esac
  else
    PS1="\[\e]133;A;burl=$__burl_n\a\]\[\e]133;B;burl=$__burl_n\a\]"
  fi
}
# The sum sets the flag in this shell. A function inside $( ) could not.
PS0='${__burl_n:0:$((__burl_ran=1, 0))}$(__burl_start)'
if [[ $(declare -p PROMPT_COMMAND 2>/dev/null) == "declare -a"* ]]; then
  PROMPT_COMMAND=(__burl_first "${PROMPT_COMMAND[@]}" __burl_last)
else
  PROMPT_COMMAND="__burl_first${PROMPT_COMMAND:+; $PROMPT_COMMAND}; __burl_last"
fi
