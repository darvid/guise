_guise_shell=bash
case "$(declare -p PROMPT_COMMAND 2>/dev/null)" in
  *"_guise_refresh"*) ;;
  "declare -a "*) PROMPT_COMMAND+=(_guise_refresh) ;;
  *) PROMPT_COMMAND="${PROMPT_COMMAND:+$PROMPT_COMMAND; }_guise_refresh" ;;
esac
if ! declare -F cd >/dev/null; then
  cd() { builtin cd "$@" || return; _guise_refresh; }
fi
_guise_apply refresh
