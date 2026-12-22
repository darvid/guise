_guise_complete() {
    local cur="${COMP_WORDS[COMP_CWORD]}" item
    local -a words
    COMPREPLY=()
    # Readline splits targets at ':'. Reassemble them for the CLI but
    # replace only the fragment after the last word break.
    local -a COMP_WORDS=("${COMP_WORDS[@]}")
    local COMP_CWORD=$COMP_CWORD i trim=
    for ((i=2; i<=COMP_CWORD; i++)); do
        [[ ${COMP_WORDS[i]} == : ]] || continue
        local start=$i head=:
        if (( i>2 )) && [[ ${COMP_WORDS[i-1]} != create && ${COMP_WORDS[i-1]} != rename && ${COMP_WORDS[i-1]} != delete && ${COMP_WORDS[i-1]} != *:* ]]; then
            start=$((i-1)); head="${COMP_WORDS[start]}:"
        fi
        if (( i+1>=COMP_CWORD )); then trim=$head; fi
        if (( i<COMP_CWORD )); then ((i+=1)); head="${head}${COMP_WORDS[i]}"; fi
        COMP_WORDS=("${COMP_WORDS[@]:0:start}" "$head" "${COMP_WORDS[@]:i+1}")
        COMP_CWORD=$((COMP_CWORD-i+start))
        i=$start
    done
    cur="${COMP_WORDS[COMP_CWORD]}"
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
    while IFS= read -r item; do COMPREPLY+=("${item#"$trim"}"); done < <(
        @GUISE@ __complete -- "${words[@]}" "$cur" 2>/dev/null
    )
}
complete -F _guise_complete guise
