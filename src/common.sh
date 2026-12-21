_guise_path() {
  local dir=@SHIMS@
  case "$PATH:" in
    "$dir:"*) ;;
    *) export PATH="$dir:${PATH//"$dir:"/}" ;;
  esac
}
_guise_apply() {
  local code
  case $- in *a*|*x*) echo 'guise: disable allexport and tracing first' >&2; return 1;; esac
  _guise_path
  code=$(@GUISE@ __hook "$_guise_shell" "$@") || {
    if [ "$1" = refresh ] || [ "$1" = chdir ]; then
      _guise_pwd=
      echo "guise: shell still has the previous environment; correct the error or run guise off" >&2
    fi
    return 1
  }
  eval "$code" || return 1
  _guise_pwd=$PWD
}
_guise_refresh() {
  _guise_path
  if [ "${_guise_pwd-}" != "$PWD" ]; then
    case $- in
      *i*) _guise_apply chdir ;;
      *) _guise_apply refresh ;;
    esac
  fi
}
guise() {
  case "${1-}" in
    use|switch|auto|off) _guise_apply "$@" ;;
    rename)
      @GUISE@ "$@" || return
      shift
      if [ "${1-}" = -- ]; then shift; fi
      [ "$#" -ge 2 ] || return 0
      if [ "${GUISE_SESSION_OVERRIDE-}" = "$1" ]; then
        _guise_apply use "${3-$2}" || { _guise_apply clear; return 1; }
      else
        _guise_apply refresh || { _guise_apply clear; return 1; }
      fi
      ;;
    delete)
      @GUISE@ "$@" || return
      _guise_apply deleted || { _guise_apply clear; return 1; }
      ;;
    bind|unbind|trust|untrust|add|remove|init) @GUISE@ "$@" && _guise_apply refresh ;;
    *) @GUISE@ "$@" ;;
  esac
}
