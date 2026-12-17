#!/bin/sh
# Measures the reborn binary $1 in the X session of $DISPLAY, and fails above the limits:
#   the binary: at most 1.5 MiB;
#   a daemon left alone once it has saved the session: at most 5 MiB of memory, and
#   at most one clock tick (10 ms) of processor time in 10 seconds, that is 0.1 %.
set -eu
bin=$(realpath "$1")
max_size=$((1536 * 1024))
max_rss_kib=5120
max_ticks=1
idle=10

size=$(stat -c %s "$bin")
echo "binary: $size bytes"

root=$(mktemp -d)
mkdir -p "$root/home" "$root/data/applications"
export HOME="$root/home" XDG_STATE_HOME="$root/state" XDG_DATA_HOME="$root/data" \
    XDG_DATA_DIRS="$root/sysdata"
"$bin" daemon 2>"$root/daemon.log" &
pid=$!
trap 'kill $pid 2>/dev/null; rm -rf "$root"' EXIT

n=0
until ls "$root/state/reborn/snapshots/"* >/dev/null 2>&1; do
    n=$((n + 1))
    if [ $n -gt 100 ] || ! kill -0 $pid 2>/dev/null; then
        echo "the daemon saved no snapshot:"; cat "$root/daemon.log"; exit 1
    fi
    sleep 0.1
done
sleep 2

ticks() { awk '{ print $14 + $15 }' "/proc/$pid/stat"; }
before=$(ticks)
sleep $idle
after=$(ticks)
spent=$((after - before))
rss=$(awk '/^VmRSS:/ { print $2 }' "/proc/$pid/status")
peak=$(awk '/^VmHWM:/ { print $2 }' "/proc/$pid/status")
echo "memory: $rss KiB now, $peak KiB at most"
echo "processor: $spent clock ticks in ${idle} s at rest"

failed=0
[ "$size" -le $max_size ] || { echo "the binary is over $max_size bytes"; failed=1; }
[ "$peak" -le $max_rss_kib ] || { echo "the daemon used over $max_rss_kib KiB"; failed=1; }
[ "$spent" -le $max_ticks ] || { echo "the daemon is not at rest"; failed=1; }
exit $failed
