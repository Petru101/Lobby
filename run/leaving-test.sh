#!/bin/bash
# Uninstalling games and deleting downloads while Lobby is busy: what the cards and a game's page
# say at each moment (LOBBY_SNAPSHOT_DO). run/leaving-test.sh "<script>" ["<slow>"] [program], in a
# made-up home with three small games and no drives, so nothing real can be deleted.
# Delta Quest is a Steam game; STEAM_GONE=<s> removes it that long after the window starts, as
# Steam does. EXTRA=<VAR=value> is for the window. The picture is in that home (out.png).
# SAVES=1 gives Alpha and Beta Quest saves in their own folders; BACK=<s> puts Alpha Quest's folder
# back without them that long after the window starts, as installing it again does.
# WAITING=1 adds two downloads not installed: Epsilon Quest.zip, and Zeta Quest.zip with a .z01.
# LOCK=<file or folder in that home> can't be deleted (for a delete that fails).
dir=$(cd "$(dirname "$0")/.." && pwd)
t=$(realpath "$HOME")/.cache/lobby-test/leaving
real=/var/home/$(basename "$HOME")
chmod -R u+w "$t" 2>/dev/null; rm -rf "$t"; mkdir -p "$t/home/Downloads" "$t/home/.config/lobby" "$t/home/.local/share/Steam/steamapps"
echo off > "$t/home/.config/lobby/free-daily"
cp "${3:-$dir/target/release/lobby}" "$t/home/lobby-bin"
for g in Alpha Beta Gamma; do
    f="$t/home/Games/$g Quest"; mkdir -p "$f/data"
    cp /bin/true "$f/$g Quest.x86_64"; chmod +x "$f/$g Quest.x86_64"; head -c 3000000 /dev/urandom > "$f/data/level.pak"
    (cd "$t/home/Games" && python3 -c "import shutil,sys; shutil.make_archive(sys.argv[1], 'zip', '.', sys.argv[2])" "$t/home/Downloads/$g Quest" "$g Quest")
    echo "$HOME/Downloads/$g Quest.zip" > "$f/.lobby-download"
done
if [ -n "$WAITING" ]; then
    for g in Epsilon Zeta; do cp "$t/home/Downloads/Alpha Quest.zip" "$t/home/Downloads/$g Quest.zip"; done
    head -c 2000000 /dev/urandom > "$t/home/Downloads/Zeta Quest.z01"
fi
if [ -n "$SAVES" ]; then
    cp -r "$t/home/Games/Alpha Quest" "$t/again"
    for g in Alpha Beta; do mkdir "$t/home/Games/$g Quest/Saves"; echo "$g's progress" > "$t/home/Games/$g Quest/Saves/1.sav"; touch -d "+1 hour" "$t/home/Games/$g Quest/Saves/1.sav"; done
fi
lib="$t/home/.local/share/Steam/steamapps"
printf '"libraryfolders"\n{\n\t"0"\n\t{\n\t\t"path"\t\t"%s"\n\t}\n}\n' "$real/.local/share/Steam" > "$lib/libraryfolders.vdf"
mkdir -p "$lib/common/Delta Quest"; cp /bin/true "$lib/common/Delta Quest/delta.x86_64"
printf '"AppState"\n{\n\t"appid"\t\t"999990"\n\t"name"\t\t"Delta Quest"\n\t"StateFlags"\t\t"4"\n\t"installdir"\t\t"Delta Quest"\n}\n' > "$lib/appmanifest_999990.acf"
[ -n "$LOCK" ] && chmod a-w "$t/home/$LOCK"
cat > "$t/run.sh" <<R
#!/bin/sh
exec bwrap --dev-bind / / --tmpfs /run/media --bind "${t/#$HOME/$real}/home" $real --setenv LOBBY_PAD_DRY 1 --chdir $real $real/lobby-bin "\$@"
R
chmod +x "$t/run.sh"
host-spawn "$t/run.sh" scan > "$t/scan.txt" 2>&1
host-spawn "$t/run.sh" leftovers >> "$t/scan.txt" 2>&1
[ -n "$STEAM_GONE" ] && (sleep "$STEAM_GONE"; rm -r "$lib/appmanifest_999990.acf" "$lib/common/Delta Quest"; echo "do: Steam removed Delta Quest") &
[ -n "$BACK" ] && (sleep "$BACK"; cp -r "$t/again" "$t/home/Games/Alpha Quest"; echo "do: Alpha Quest is installed again") &
LOBBY_BIN=$t/run.sh "$dir/run/snapshot.sh" "$real/out.png" $EXTRA LOBBY_SNAPSHOT_DO="$1" LOBBY_SNAPSHOT_SLOW="$2" 2>&1 | grep "^do:\|panicked\|CRITICAL"
[ -n "$SHOW" ] && cat "$t/scan.txt"
echo "left in Games: $(ls "$t/home/Games" | tr '\n' ',') in Downloads: $(ls "$t/home/Downloads" | tr '\n' ',')"
[ -n "$SAVES" ] && (cd "$t/home" && find Games -name "*.sav" -exec grep -H . {} +; echo "copies kept:"; find .local/share/lobby/save-backups -type f; echo "in the Trash:"; find .local/share/Trash -name "*.sav")
exit 0
