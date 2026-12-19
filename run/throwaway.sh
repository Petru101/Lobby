#!/bin/sh
# Lobby with the real library, and everything it writes in the home thrown away: for checks that
# press things which save (LOBBY_BIN=run/throwaway.sh run/snapshot.sh out.png ...). Runs on the
# host. Drives stay writable. Not a copied library with XDG_DATA_HOME: its scan rewrote the app
# menu's entries to point into the copy.
home=$(realpath "$HOME")
set -- "$home/Projects/lobby/target/release/lobby" "$@"
for d in .local/share/lobby .local/share/applications .local/share/gamefix .config/lobby; do
    [ -d "$home/$d" ] && set -- --overlay-src "$home/$d" --tmp-overlay "$home/$d" "$@"
done
exec bwrap --dev-bind / / "$@"
