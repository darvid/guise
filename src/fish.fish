function _guise_path
    if test "$PATH[1]" != @SHIMS@
        set -gx PATH @SHIMS@ (string match -v -- @SHIMS@ $PATH)
    end
end
function _guise_apply
    _guise_path
    set -l code (@GUISE@ __hook fish $argv | string collect)
    or return 1
    test -n "$code"; or return 1
    eval "$code"
end
function _guise_refresh --on-variable PWD
    if status is-interactive
        _guise_apply chdir
    else
        _guise_apply refresh
    end
end
function _guise_prompt --on-event fish_prompt
    _guise_path
end
function guise
    switch "$argv[1]"
        case use switch auto off
            _guise_apply $argv
        case delete
            @GUISE@ $argv; or return 1
            if not _guise_apply deleted
                _guise_apply clear
                return 1
            end
        case bind unbind trust untrust add remove init
            @GUISE@ $argv; and _guise_apply refresh
        case '*'
            @GUISE@ $argv
    end
end
_guise_apply refresh
