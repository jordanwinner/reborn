# Fish completion for reborn.

complete -c reborn -f

complete -c reborn -n __fish_is_first_arg -a daemon -d 'Watch the session, and restore it first if the last one was cut off'
complete -c reborn -n __fish_is_first_arg -a status -d 'Show the session, the last snapshot and the quarantine'
complete -c reborn -n __fish_is_first_arg -a list -d 'List the applications of the last snapshot'
complete -c reborn -n __fish_is_first_arg -a restore -d 'Restore the last snapshot now, or only show what would happen'
complete -c reborn -n __fish_is_first_arg -a forget -d 'Erase the snapshots, the restore journal and the quarantine'
complete -c reborn -n __fish_is_first_arg -a end -d 'Mark the session as ended properly, at logout or shutdown'
complete -c reborn -n __fish_is_first_arg -a update -d 'Update reborn if there is a newer version, after asking'
complete -c reborn -n __fish_is_first_arg -a banner -d 'Show the REBORN banner'
complete -c reborn -n __fish_is_first_arg -s h -l help -d 'Show the help'
complete -c reborn -n __fish_is_first_arg -s V -l version -d 'Show the version'

complete -c reborn -n '__fish_prev_arg_in restore' -l dry-run -d 'Only show what would happen'
complete -c reborn -n '__fish_prev_arg_in update' -l once -d 'What the first terminal runs'
complete -c reborn -n '__fish_prev_arg_in update' -l on -d 'Ask in the first terminal after each start of the machine'
complete -c reborn -n '__fish_prev_arg_in update' -l off -d 'No longer ask in the first terminal'
