_guise_shell=zsh
autoload -Uz add-zsh-hook
add-zsh-hook chpwd _guise_refresh
add-zsh-hook precmd _guise_refresh
_guise_apply refresh
