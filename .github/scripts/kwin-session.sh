#!/bin/bash
# Runs the KWin tests in an Arch Linux container: KWin 6 on a virtual screen, drawn in
# software on the render node of vgem, in a session bus of its own, as a regular user.
set -eu
pacman -Syu --noconfirm --needed git rust kwin foot ttf-dejavu dbus libcap > /dev/null
setcap -r /usr/bin/kwin_wayland
chmod 666 /dev/dri/*
useradd --create-home tester
chown -R tester .
su tester --shell /bin/bash --command 'bash -eu' <<'SESSION'
export XDG_RUNTIME_DIR="$(mktemp -d)" XDG_CONFIG_HOME="$(mktemp -d)"
export KWIN_RENDER_NODES="$(ls /dev/dri/renderD* | head -n 1)" MESA_LOADER_DRIVER_OVERRIDE=kms_swrast
export QT_LOGGING_RULES='kwin_scripting.debug=true' QT_FORCE_STDERR_LOGGING=1
printf '[Desktops]\nNumber=4\nRows=1\n' > "$XDG_CONFIG_HOME/kwinrc"
cargo test --locked --test kwin_live --test e2e --no-run
dbus-run-session -- bash -eu <<'BUS'
kwin_wayland --virtual --no-lockscreen --width 1920 --height 1080 --socket wayland-reborn > "$XDG_RUNTIME_DIR/kwin.log" 2>&1 &
on_the_bus() {
    dbus-send --session --print-reply --dest=org.freedesktop.DBus /org/freedesktop/DBus \
        org.freedesktop.DBus.NameHasOwner string:org.kde.KWin | grep -q true
}
for _ in $(seq 150); do on_the_bus && break; sleep 0.2; done
on_the_bus || { cat "$XDG_RUNTIME_DIR/kwin.log"; exit 1; }
export WAYLAND_DISPLAY=wayland-reborn XDG_CURRENT_DESKTOP=KDE
kwin_wayland --version
cargo test --locked --test kwin_live -- --include-ignored --nocapture --test-threads=1 \
    || { cat "$XDG_RUNTIME_DIR/kwin.log"; exit 1; }
cargo test --locked --test e2e kwin_ -- --include-ignored --nocapture \
    || { cat "$XDG_RUNTIME_DIR/kwin.log"; exit 1; }
BUS
SESSION
