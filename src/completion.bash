_guise_complete() {
    local cur="${COMP_WORDS[COMP_CWORD]}" item
    local -a words
    COMPREPLY=()
    if [[ ${COMP_WORDS[1]-} == exec && ${COMP_WORDS[3]-} == -- && $COMP_CWORD -ge 4 ]]; then
        if [[ $COMP_CWORD == 4 ]]; then
            while IFS= read -r item; do COMPREPLY+=("$item"); done < <(compgen -c -- "$cur")
        fi
        return 0
    fi
    if [[ ( ${COMP_WORDS[1]-} == bind && $COMP_CWORD == 3 ) ||
          ( ${COMP_WORDS[1]-} == unbind && $COMP_CWORD == 2 ) ]]; then
        type compopt &>/dev/null && compopt -o filenames 2>/dev/null
        while IFS= read -r item; do COMPREPLY+=("$item"); done < <(compgen -d -- "$cur")
        return 0
    fi
    words=("${COMP_WORDS[@]:1:COMP_CWORD-1}")
    if [[ ${words[0]-} == create && ${words[${#words[@]}-1]-} == = ]]; then
        unset 'words[${#words[@]}-1]'
    fi
    while IFS= read -r item; do COMPREPLY+=("$item"); done < <(
        @GUISE@ __complete -- "${words[@]}" "$cur" 2>/dev/null
    )
}
complete -F _guise_complete guise
