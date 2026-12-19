#!/bin/bash
# Uninstalls a real game, installs it again from its download with its Windows setup kept somewhere
# else, and puts its old saves back: host-spawn run/reinstall-test.sh <game id>. Everything happens
# in a view of the disk whose changes are thrown away (the home and the games' drive), with no
# network, screen or sound; pictures and a log in ~/.cache/lobby-test/reinstall.
set -u
dir=$(cd "$(dirname "$0")/.." && pwd); home=$(realpath "$HOME"); out=$home/.cache/lobby-test/reinstall; mkdir -p "$out"
# A bus that starts nothing by itself: the desktop's portals and wallet crashed in here, each with a
# crash report on the real desktop.
echo '<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>' > "$out/bus.conf"
games=/run/media/$(basename "$home")/Games
args=(--ro-bind / / --dev-bind /dev /dev --proc /proc --tmpfs "$home" --tmpfs "/run/user/$(id -u)" --tmpfs /tmp --perms 1777 --dir /tmp/.X11-unix --overlay-src "$games" --tmp-overlay "$games")
for path in "$home"/.[!.]* "$home"/*; do
    if [ -L "$path" ]; then args+=(--symlink "$(readlink "$path")" "$path")
    elif [ -d "$path" ] && bwrap --ro-bind / / --overlay-src "$path" --tmp-overlay "$path" true 2>/dev/null; then args+=(--overlay-src "$path" --tmp-overlay "$path")
    elif [ -e "$path" ]; then args+=(--ro-bind "$path" "$path"); fi
done
timeout 560 bwrap "${args[@]}" --bind "$out" "$out" --unshare-net --unshare-pid --die-with-parent --chdir "$home" --setenv HOME "/home/$(basename "$home")" --unsetenv DBUS_SESSION_BUS_ADDRESS --unsetenv DISPLAY --unsetenv WAYLAND_DISPLAY --setenv XDG_RUNTIME_DIR "/run/user/$(id -u)" --setenv SDL_AUDIODRIVER dummy --setenv PULSE_SERVER none --setenv OUT "$out" --setenv G "$1" --setenv BIN "$dir/target/release/lobby" dbus-run-session --config-file="$out/bus.conf" -- bash 2>"$out/errors.txt" -c '
    cp "$BIN" ~/.local/bin/lobby; L=~/.local/bin/lobby
    kwin_wayland --virtual --xwayland --no-lockscreen --width 1280 --height 720 --socket lobby-test >/dev/null 2>&1 &
    for _ in {1..20}; do [ -S "$XDG_RUNTIME_DIR/lobby-test" ] && break; sleep 0.5; done; sleep 3
    export WAYLAND_DISPLAY=lobby-test DISPLAY=:$(ls /tmp/.X11-unix | head -1 | tr -d X)
    play() {
        "$L" play "$G" >/dev/null 2>&1 & sleep 45
        w=$(xwininfo -root -tree 2>/dev/null | grep -E "^ +0x" | grep -v "has no name" | grep -E " [0-9]{3,5}x[0-9]{3,5}\+" | head -1 | awk "{print \$1}")
        [ -n "$w" ] && import -silent -window "$w" "$OUT/$1.png"; echo "   window: ${w:-none}"
        "$L" stop "$G" 2>&1 | tail -1; sleep 8
    }
    files() { "$L" how "$G" | sed -n "s/^Saves[^:]*: //p" | while read -r d; do echo "   in $d:"; (cd "$d" && find . -type f -printf "   %s %TY-%Tm-%Td %TH:%TM %p\n" | grep -v Player); done; }
    about() { "$L" saved-games | grep -B99 -A1 "($G)" | grep -A1 "installed:\|($G)" | grep "nstalled:\|($G)\|was removed" | tail -3; }
    "$L" scan >/dev/null 2>&1
    echo "1. before"; files; about
    echo "2. uninstalled"; "$L" uninstall "$G" 2>&1 | tail -4; "$L" scan >/dev/null 2>&1; "$L" backups >/dev/null; about; "$L" backups "$G" restore 2>&1 | tail -1
    echo "3. installed again, its Windows setup beside it"; "$L" windows-setups beside 2>&1 | head -1; "$L" install "$G" 2>&1 | tail -3; "$L" scan >/dev/null 2>&1; "$L" how "$G" | sed -n 2p; "$L" backups >/dev/null; about; "$L" backups "$G" restore 2>&1 | tail -1
    echo "4. started, with no saves"; play new; files; "$L" backups >/dev/null; about; "$L" backups "$G" | grep "^ *[0-9]"
    echo "5. put back"; n=$("$L" backups "$G" | grep -c "^ *[0-9]"); "$L" backups "$G" restore ${N:-$n}; files; about
    echo "6. started again"; play back; files; grep "saves restored" ~/.local/state/lobby/lobby.log | tail -1
' 2>&1 | tee "$out/log.txt"
