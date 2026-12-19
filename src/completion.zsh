_guise_complete() {
    emulate -L zsh
    local -a candidates prior
    if [[ $words[2] == exec && $words[4] == -- && CURRENT -ge 5 ]]; then
        (( CURRENT == 5 )) && _command_names
        return
    fi
    if [[ ( $words[2] == bind && CURRENT == 4 ) || ( $words[2] == unbind && CURRENT == 3 ) ]]; then
        _files -/
        return
    fi
    prior=("${(@)words[2,CURRENT-1]}")
    candidates=("${(@f)$(@GUISE@ __complete -- "${prior[@]}" "$PREFIX" 2>/dev/null)}")
    compadd -- "${candidates[@]}"
}
_guise_register_completion() {
    if (( $+functions[compdef] )); then
        compdef _guise_complete guise
        add-zsh-hook -d precmd _guise_register_completion 2>/dev/null || true
    fi
}
autoload -Uz add-zsh-hook
if (( $+functions[compdef] )); then
    _guise_register_completion
else
    add-zsh-hook precmd _guise_register_completion
fi
