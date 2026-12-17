#!/bin/bash
# Runs the Hyprland tests as a regular user in an Arch Linux container: Hyprland refuses root.
set -eu
pacman -Syu --noconfirm --needed git rust hyprland foot ttf-dejavu seatd > /dev/null
useradd --create-home tester
chown -R tester .
seatd -g tester > /tmp/seatd.log 2>&1 &
sleep 1
su tester --shell /bin/bash --command 'bash -eu' <<'SESSION'
export XDG_RUNTIME_DIR="$(mktemp -d)" HYPRLAND_HEADLESS_ONLY=1 LIBSEAT_BACKEND=seatd AQ_TRACE=1
cat > "$XDG_RUNTIME_DIR/hyprland.lua" <<'LUA'
hl.monitor({ output = "HEADLESS-1", mode = "1920x1080@60", position = "0x0", scale = "1" })
hl.config({ animations = { enabled = false }, debug = { enable_stdout_logs = true } })
LUA
cargo test --locked --test hyprland_live --test e2e --no-run
Hyprland --config "$XDG_RUNTIME_DIR/hyprland.lua" > "$XDG_RUNTIME_DIR/hyprland.log" 2>&1 &
for _ in $(seq 150); do ls "$XDG_RUNTIME_DIR"/hypr/*/.socket.sock > /dev/null 2>&1 && break; sleep 0.2; done
socket="$(ls "$XDG_RUNTIME_DIR"/hypr/*/.socket.sock 2> /dev/null)" || {
    grep -iE "aquamarine|crit|err|gbm|egl|drm|alloc|backend|seat|udev" "$XDG_RUNTIME_DIR/hyprland.log" | tail -n 80
    cat /tmp/seatd.log
    exit 1
}
instance="$(dirname "$socket")"
export HYPRLAND_INSTANCE_SIGNATURE="$(basename "$instance")"
export WAYLAND_DISPLAY="$(sed -n 2p "$instance/hyprland.lock")"
hyprctl version | head -n 1
hyprctl output create headless HEADLESS-1 || true
hyprctl monitors | head -n 3
cargo test --locked --test hyprland_live -- --include-ignored --nocapture --test-threads=1
cargo test --locked --test e2e hyprland_ -- --include-ignored --nocapture
SESSION
