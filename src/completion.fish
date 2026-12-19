function _guise_complete
    set -l words (commandline -opc)
    set -l current (commandline -ct)
    if test "$words[2]" = exec; and test "$words[4]" = --
        if test (count $words) -eq 4
            __fish_complete_command "$current"
        end
        return
    end
    if test "$words[2]" = bind; and test (count $words) -eq 3
        __fish_complete_directories "$current"
        return
    end
    if test "$words[2]" = unbind; and test (count $words) -eq 2
        __fish_complete_directories "$current"
        return
    end
    @GUISE@ __complete -- $words[2..-1] "$current" 2>/dev/null
end
complete -c guise -f -a '(_guise_complete)'
