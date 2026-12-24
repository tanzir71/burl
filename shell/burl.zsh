# Burl shell marks for zsh. Not run yet.
# Start zsh with ZDOTDIR set to a folder whose .zshrc restores ZDOTDIR, sources the person's own files, then this one.
[[ -n $__burl_n || -z $BURL_NONCE ]] && return
typeset -g __burl_n=$BURL_NONCE __burl_ran=0
unset BURL_NONCE
autoload -Uz add-zsh-hook

__burl_mark() { printf '\e]%s;burl=%s\a' "$1" "$__burl_n" }
__burl_esc() { local s=${1//\\/\\\\}; s=${s//;/\\x3b}; s=${s//$'\n'/\\x0a}; print -rn -- "$s" }
__burl_preexec() { __burl_ran=1; __burl_mark "633;E;$(__burl_esc "$1")"; __burl_mark "133;C" }
__burl_precmd() {
  local code=$?
  if (( __burl_ran )); then __burl_mark "133;D;$code"; __burl_ran=0; fi
  [[ -z $BURL_KEEP_PROMPT ]] && printf '\e[H\e[2J'
  __burl_mark "633;P;Cwd=$(__burl_esc "$PWD")"
  local a=$'%{\e]133;A;burl='$__burl_n$'\a%}' b=$'%{\e]133;B;burl='$__burl_n$'\a%}'
  if [[ -n $BURL_KEEP_PROMPT ]]; then
    [[ $PROMPT == *'133;A'* ]] || PROMPT="$a$PROMPT$b"
  else
    PROMPT="$a$b" RPROMPT=
  fi
}
precmd_functions=(__burl_precmd $precmd_functions)
add-zsh-hook preexec __burl_preexec
