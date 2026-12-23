# Bash completion for reborn.

_reborn() {
    local cur=${COMP_WORDS[COMP_CWORD]}
    COMPREPLY=()
    if ((COMP_CWORD == 1)); then
        mapfile -t COMPREPLY < <(compgen -W 'daemon status list restore forget end update banner -h --help -V --version' -- "$cur")
    elif ((COMP_CWORD == 2)) && [[ ${COMP_WORDS[1]} == restore ]]; then
        mapfile -t COMPREPLY < <(compgen -W '--dry-run' -- "$cur")
    elif ((COMP_CWORD == 2)) && [[ ${COMP_WORDS[1]} == update ]]; then
        mapfile -t COMPREPLY < <(compgen -W '--once --on --off' -- "$cur")
    fi
}

complete -F _reborn reborn
