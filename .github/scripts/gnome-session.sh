#!/bin/bash
# Runs the GNOME tests: GNOME Shell without a screen, on a virtual monitor, with the
# reborn extension enabled, in a session bus of its own.
set -eu
export XDG_RUNTIME_DIR="$(mktemp -d)"
uuid=reborn@pro1gramer-hic.github.io
mkdir -p "$HOME/.local/share/gnome-shell/extensions"
cp -r "extension/$uuid" "$HOME/.local/share/gnome-shell/extensions/"
cargo test --locked --test gnome_live --test e2e --no-run
dbus-run-session -- bash -eu <<'BUS'
gsettings set org.gnome.shell disable-user-extensions false
gsettings set org.gnome.shell enabled-extensions "['reborn@pro1gramer-hic.github.io']"
gnome-shell --headless --wayland --no-x11 --virtual-monitor 1920x1080 > "$XDG_RUNTIME_DIR/shell.log" 2>&1 &
on_the_bus() {
    dbus-send --session --print-reply --dest=org.freedesktop.DBus /org/freedesktop/DBus \
        org.freedesktop.DBus.NameHasOwner string:org.reborn.Shell | grep -q true
}
for _ in $(seq 150); do on_the_bus && break; sleep 0.2; done
on_the_bus || { cat "$XDG_RUNTIME_DIR/shell.log"; exit 1; }
gnome-shell --version
export WAYLAND_DISPLAY=wayland-0 XDG_CURRENT_DESKTOP=GNOME
cargo test --locked --test gnome_live -- --include-ignored --nocapture --test-threads=1 \
    || { cat "$XDG_RUNTIME_DIR/shell.log"; exit 1; }
cargo test --locked --test e2e gnome_ -- --include-ignored --nocapture \
    || { cat "$XDG_RUNTIME_DIR/shell.log"; exit 1; }
BUS
