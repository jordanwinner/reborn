#!/bin/bash
# Runs the Hyprland tests in an Arch Linux container, as a regular user. Hyprland needs a
# graphics card, which the CI has not: it runs as a window of KWin, itself on a virtual
# screen, both drawn in software on the card of vgem.
set -eu
pacman -Syu --noconfirm --needed git rust hyprland kwin foot ttf-dejavu dbus libcap > /dev/null
setcap -r /usr/bin/kwin_wayland
# Mesa draws in software into buffers that only the main node of a card may create, while
# compositors open its render node: the render node becomes a second name of the main one.
for card in /sys/class/drm/card?; do
    case "$(readlink -f "$card/device")" in *vgem*) vgem="$card" ;; esac
done
render="$(ls /dev/dri/renderD* | head -n 1)"
rm "$render"
mknod "$render" c $(tr : ' ' < "$vgem/dev")
chmod 666 "$render"
useradd --create-home tester
chown -R tester .
su tester --shell /bin/bash --command 'bash -eu' <<'SESSION'
export HOME=/home/tester XDG_RUNTIME_DIR="$(mktemp -d)" MESA_LOADER_DRIVER_OVERRIDE=kms_swrast
export KWIN_RENDER_NODES="$(ls /dev/dri/renderD* | head -n 1)"
cargo test --locked --test hyprland_live --test e2e --no-run
give_up() { cat "$XDG_RUNTIME_DIR"/*.log; exit 1; }
wait_for() { for _ in $(seq 100); do "$@" > /dev/null 2>&1 && return; sleep 0.2; done; give_up; }
dbus-run-session kwin_wayland --virtual --no-lockscreen --width 1920 --height 1080 --socket kwin > "$XDG_RUNTIME_DIR/kwin.log" 2>&1 &
wait_for test -S "$XDG_RUNTIME_DIR/kwin"
WAYLAND_DISPLAY=kwin Hyprland > "$XDG_RUNTIME_DIR/hyprland.log" 2>&1 &
wait_for sh -c 'ls "$XDG_RUNTIME_DIR"/hypr/*/.socket.sock && ls "$XDG_RUNTIME_DIR"/wayland-1'
export HYPRLAND_INSTANCE_SIGNATURE="$(ls "$XDG_RUNTIME_DIR/hypr")" WAYLAND_DISPLAY=wayland-1 XDG_CURRENT_DESKTOP=Hyprland
wait_for sh -c 'hyprctl monitors | grep -q WAYLAND-1'
hyprctl version | head -n 1
cargo test --locked --test hyprland_live -- --include-ignored --nocapture --test-threads=1 || give_up
cargo test --locked --test e2e hyprland_ -- --include-ignored --nocapture || give_up
SESSION
