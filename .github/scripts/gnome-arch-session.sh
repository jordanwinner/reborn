#!/bin/bash
# Runs the GNOME tests in an Arch Linux container, which has the latest GNOME Shell, as a
# regular user.
set -eu
pacman -Syu --noconfirm --needed git rust gnome-shell foot ttf-dejavu dbus bubblewrap > /dev/null
mkdir -p /run/dbus
dbus-daemon --system --fork
useradd --create-home tester
chown -R tester .
su tester --shell /bin/bash --command .github/scripts/gnome-session.sh
