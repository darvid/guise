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
    rename|environment)
      @GUISE@ "$@" || return
      if [ "$1" = environment ]; then
        shift
        case "${1-}" in
          list) return 0 ;;
          delete) _guise_apply deleted || { _guise_apply clear; return 1; }; return ;;
          create) _guise_apply refresh; return ;;
          rename) ;;
          *) return 0 ;;
        esac
      fi
      shift
      if [ "${1-}" = -- ]; then shift; fi
      [ "$#" -ge 2 ] || return 0
      _guise_apply renamed "$1,${3-$2}" || { _guise_apply clear; return 1; }
      ;;
    delete)
      @GUISE@ "$@" || return
      _guise_apply deleted || { _guise_apply clear; return 1; }
      ;;
    bind|unbind|trust|untrust|add|remove|init|set|unset|isolate|inherit) @GUISE@ "$@" && _guise_apply refresh ;;
    *) @GUISE@ "$@" ;;
  esac
}
