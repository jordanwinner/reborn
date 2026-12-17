#!/bin/sh
# Installs the .rpm given as $1 on a fresh Fedora, as root, and checks what it puts in
# place and what it leaves behind, first without systemd, then with it.
set -eu
rpm=$(realpath "$1")
ext=/usr/share/gnome-shell/extensions/reborn@pro1gramer-hic.github.io
wants=/etc/systemd/user/graphical-session.target.wants/reborn.service

check_installed() {
    out=$(dnf install -y "$rpm" 2>&1) || { echo "$out"; exit 1; }
    echo "$out"
    echo "$out" | grep -q "██████╗ ███████╗" || { echo "no banner at install"; exit 1; }
    reborn --version
    rpm -q --requires reborn
    for path in /usr/lib/systemd/user/reborn.service /etc/xdg/autostart/reborn.desktop \
        "$ext/extension.js" "$ext/metadata.json" /usr/share/licenses/reborn/LICENSE; do
        if [ ! -f "$path" ]; then
            echo "missing: $path; the package holds:"
            rpm -ql reborn
            exit 1
        fi
    done
}

check_removed() {
    dnf remove -y reborn
    for path in /usr/bin/reborn /usr/lib/systemd/user/reborn.service \
        /etc/xdg/autostart/reborn.desktop "$ext" "$wants" /usr/share/licenses/reborn; do
        if [ -e "$path" ] || [ -L "$path" ]; then
            echo "left behind: $path"
            exit 1
        fi
    done
}

echo "--- without systemd"
if command -v systemctl; then echo "systemd is already there"; exit 1; fi
check_installed
check_removed

echo "--- with systemd"
dnf install -y --setopt=install_weak_deps=False systemd
check_installed
test -L "$wants" || { echo "the service is not enabled for every user"; exit 1; }
check_removed
echo "--- ok"
