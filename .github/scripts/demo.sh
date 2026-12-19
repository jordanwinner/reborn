#!/bin/sh
# Records the demo of the README: a session on a virtual screen, a power cut, and reborn
# bringing it back. Usage: demo.sh <reborn binary> <gif to write>
set -eu
reborn=$(realpath "$1")
out=$(realpath -m "$2")
root=$(mktemp -d)
frames="$root/frames"
mkdir -p "$frames" "$root/home/projects/reborn" "$root/home/notes"
export HOME="$root/home" XDG_STATE_HOME="$root/state" XDG_CONFIG_HOME="$root/config"
export DISPLAY=:99 NO_COLOR=1
width=1280
height=720
count=0

Xvfb "$DISPLAY" -screen 0 "${width}x${height}x24" -nolisten tcp &
until xdpyinfo >/dev/null 2>&1; do sleep 0.1; done
xsetroot -solid '#1f2430'
openbox &
sleep 1

# Adds the screen as the next frame, shown for $2 hundredths of a second, with caption $1.
shot() {
    count=$((count + 1))
    frame="$frames/$(printf '%03d' "$count")-$2.png"
    import -window root "$frame"
    caption "$frame" "$1"
}

caption() {
    convert "$1" -fill '#000000c0' -draw "rectangle 0,$((height - 64)) $width,$height" \
        -fill white -font DejaVu-Sans -pointsize 28 -gravity south -annotate +0+16 "$2" "$1"
}

"$reborn" daemon 2>/dev/null &
daemon=$!
xfce4-terminal --disable-server --working-directory="$HOME/projects/reborn" --geometry=78x20+30+40 &
xfce4-terminal --disable-server --working-directory="$HOME/notes" --geometry=78x20+650+40 &
mousepad &
window=$(xdotool search --sync --class mousepad | head -n 1)
xdotool windowsize "$window" 620 260 windowmove "$window" 330 400

for _ in $(seq 100); do
    [ "$("$reborn" list 2>/dev/null | grep -c window)" -ge 2 ] && break
    sleep 0.2
done
sleep 4
"$reborn" list
shot 'Your session: two terminals, each in its folder, and an editor' 300

pkill -9 -f xfce4-terminal || true
pkill -9 -x mousepad || true
kill -9 "$daemon"
count=$((count + 1))
convert -size "${width}x${height}" xc:black -fill white -font DejaVu-Sans -pointsize 48 \
    -gravity center -annotate +0+0 'Power cut' "$frames/$(printf '%03d' "$count")-150.png"
sleep 1
shot 'The next login: an empty desktop' 150

python3 - "$XDG_STATE_HOME/reborn/session.json" <<'PY'
import json, sys
with open(sys.argv[1], "r+") as f:
    marker = json.load(f)
    marker["boot_id"] = "the-boot-before-the-power-cut"
    f.seek(0)
    f.truncate()
    json.dump(marker, f)
PY
"$reborn" daemon 2>/dev/null &
for _ in $(seq 15); do
    sleep 0.4
    shot 'reborn brings it back' 40
done
sleep 3
shot 'Every window back in its place, each terminal in its folder' 500

convert -loop 0 $(for frame in "$frames"/*.png; do
    delay=${frame##*-}
    printf -- '-delay %s %s ' "${delay%.png}" "$frame"
done) -resize 960x540 -layers Optimize "$out"
ls -l "$out"
