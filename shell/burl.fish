# Burl shell marks for fish. Not run yet. Start with: fish -i -C 'source burl.fish'
if set -q __burl_n; or not set -q BURL_NONCE
    exit
end
set -g __burl_n $BURL_NONCE
set -e BURL_NONCE

function __burl_mark
    printf '\e]%s;burl=%s\a' "$argv[1]" $__burl_n
end
function __burl_esc
    string replace -a '\\' '\\\\' -- "$argv[1]" | string replace -a ';' '\\x3b' | string join '\\x0a'
end
function __burl_before --on-event fish_preexec
    __burl_mark "633;E;"(__burl_esc "$argv[1]")
    __burl_mark "133;C"
end
function __burl_after --on-event fish_postexec
    __burl_mark "133;D;$status"
end
functions -c fish_prompt __burl_own_prompt
function fish_prompt
    set -q BURL_KEEP_PROMPT; or printf '\e[H\e[2J'
    __burl_mark "633;P;Cwd="(__burl_esc "$PWD")
    __burl_mark "133;A"
    set -q BURL_KEEP_PROMPT; and __burl_own_prompt
    __burl_mark "133;B"
end
