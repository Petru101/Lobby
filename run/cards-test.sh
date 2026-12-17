#!/bin/bash
# Does looking for games disturb the cards? Lobby's window on an invisible screen (Xvfb, in the
# container), real mouse clicks on the first card's Play while F5 looks for games, and a
# recording: run/cards-test.sh [program]. Says how many clicks counted, and when the
# cards changed in the recording (the mouse still: only Lobby moves). Starts no game (LOBBY_PAD_DRY).
set -e
dir=$(cd "$(dirname "$0")/.." && pwd)
bin=$(realpath "${1:-$dir/target/release/lobby}")
out=$HOME/.cache/lobby-test/cards; rm -rf "$out"; mkdir -p "$out"
d=:97
x() { DISPLAY=$d xdotool "$@"; }
Xvfb $d -screen 0 1280x860x24 -ac >/dev/null 2>&1 & screen=$!
trap 'host-spawn systemctl --user stop lobby-cards 2>/dev/null; kill $screen; wait $screen 2>/dev/null' EXIT
for i in $(seq 50); do DISPLAY=$d xdotool getmouselocation >/dev/null 2>&1 && break; sleep 0.2; done
host-spawn systemd-run --user --quiet --collect --unit=lobby-cards -p StandardError=file:$out/err -p StandardOutput=file:$out/err \
    env -u WAYLAND_DISPLAY DISPLAY=$d GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none LOBBY_PAD_DRY=1 LOBBY_SNAPSHOT=$out/end.png LOBBY_SNAPSHOT_PAD=${WAIT:-45} "$bin"
for i in $(seq 60); do grep -q "pad: ready" "$out/err" 2>/dev/null && break; sleep 1; done
sleep 6
id=$(x search --onlyvisible --class lobby | tail -1)
x windowsize "$id" 1280 860 windowmove "$id" 0 0; sleep 2
# The first card of Continue playing: its Play, at the cover's lower right.
px=${PX:-174} py=${PY:-460}
x mousemove $px $py; sleep 1
ffmpeg -v error -y -f x11grab -framerate 30 -draw_mouse 0 -video_size 1280x860 -i $d -t 12 -c:v ffv1 "$out/rec.mkv" & rec=$!
sleep 1
x key F5
# Ordinary clicks, the button down for 0.2 s (over 0.5 s opens the card's menu instead).
clicks=20
for i in $(seq $clicks); do x mousedown 1; sleep 0.2; x mouseup 1; sleep 0.05; done
wait $rec
ffmpeg -v error -y -sseof -0.5 -i "$out/rec.mkv" -frames:v 1 "$out/last.png"
ffmpeg -v error -y -ss 0.5 -i "$out/rec.mkv" -frames:v 1 "$out/first.png"
echo "Clicks on Play that counted: $(grep -c '^dry' "$out/err") of $clicks"
# Each frame against the one before, over the cards only (under the bar for "Looking for…").
echo "Moments the cards changed (seconds: how much, 0-255):"
ffmpeg -v error -i "$out/rec.mkv" -vf "crop=1280:680:0:175,format=gray,tblend=all_mode=difference,signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-" -f null - \
    | awk -F'[: =]+' '/pts_time/ {for (i=1;i<=NF;i++) if ($i=="pts_time") t=$(i+1)} /YAVG/ {if ($NF>0.02) {printf "  %s: %.2f\n", t, $NF; n++}} END {if (!n) print "  none"}'
