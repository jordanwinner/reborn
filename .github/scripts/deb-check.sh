#!/bin/sh
# Installs the .deb given as $1 on a fresh Debian, as root, and checks what it puts in
# place and what it leaves behind, first without systemd, then with it.
set -eu
deb=$(realpath "$1")
ext=/usr/share/gnome-shell/extensions/reborn@pro1gramer-hic.github.io
wants=/etc/systemd/user/graphical-session.target.wants/reborn.service
completions="/usr/share/bash-completion/completions/reborn
    /usr/share/zsh/vendor-completions/_reborn
    /usr/share/fish/vendor_completions.d/reborn.fish"

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq

check_installed() {
    out=$(apt-get install -y -q "$deb" 2>&1) || { echo "$out"; exit 1; }
    echo "$out"
    echo "$out" | grep -q "██████╗ ███████╗" || { echo "no banner at install"; exit 1; }
    reborn --version
    test -f /usr/lib/systemd/user/reborn.service
    test -f /etc/xdg/autostart/reborn.desktop
    test -f "$ext/extension.js"
    test -f "$ext/metadata.json"
    test -f /usr/share/doc/reborn/copyright
    for path in $completions; do test -f "$path"; done
}

check_removed() {
    apt-get purge -y -q reborn
    for path in /usr/bin/reborn /usr/lib/systemd/user/reborn.service \
        /etc/xdg/autostart/reborn.desktop "$ext" "$wants" $completions; do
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
apt-get install -y -q --no-install-recommends systemd lintian
check_installed
test -L "$wants" || { echo "the service is not enabled for every user"; exit 1; }
lintian --fail-on error --info "$deb"
check_removed
echo "--- ok"
