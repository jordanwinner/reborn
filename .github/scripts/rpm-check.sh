#!/bin/sh
# Installs the .rpm given as $1 on a fresh Fedora, as root, and checks what it puts in
# place and what it leaves behind, first without systemd, then with it.
set -eu
rpm=$(realpath "$1")
ext=/usr/share/gnome-shell/extensions/reborn@pro1gramer-hic.github.io
wants=/etc/systemd/user/graphical-session.target.wants/reborn.service
completions="/usr/share/bash-completion/completions/reborn
    /usr/share/zsh/site-functions/_reborn
    /usr/share/fish/vendor_completions.d/reborn.fish"

check_installed() {
    out=$(dnf install -y "$rpm" 2>&1) || { echo "$out"; exit 1; }
    echo "$out"
    echo "$out" | grep -q "██████╗ ███████╗" || { echo "no banner at install"; exit 1; }
    reborn --version
    rpm -q --requires reborn
    for path in /usr/lib/systemd/user/reborn.service /etc/xdg/autostart/reborn.desktop \
        "$ext/extension.js" "$ext/metadata.json" /usr/share/licenses/reborn/LICENSE $completions; do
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
        /etc/xdg/autostart/reborn.desktop "$ext" "$wants" /usr/share/licenses/reborn $completions; do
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

echo "--- update from an older version"
dnf install -y sudo createrepo_c cpio util-linux-script >/dev/null
useradd --create-home tester
echo "tester ALL=(ALL) NOPASSWD: ALL" > /etc/sudoers.d/tester
mkdir /repo
cp "$rpm" /repo/
createrepo_c -q /repo
cat > /etc/yum.repos.d/reborn.repo <<REPO
[reborn]
name=reborn
baseurl=file:///repo
gpgcheck=0
REPO
dnf install -y "https://github.com/pro1gramer-hic/reborn/releases/download/v0.1.0/reborn-0.1.0-1.$(uname -m).rpm" >/dev/null
dnf makecache
current=$(rpm -qp --qf '%{VERSION}-%{RELEASE}' "$rpm")
# 0.1.0 has no update command: the one of the package under test does it.
new=$(mktemp -d)
chmod 755 "$new"
(cd "$new" && rpm2cpio "$rpm" | cpio -idm --quiet)
su tester -c "$new/usr/bin/reborn update" | grep -F "reborn $current is available, you have 0.1.0-1"
echo y | su tester -c "script -qec '$new/usr/bin/reborn update' /dev/null"
test "$(rpm -q --qf '%{VERSION}-%{RELEASE}' reborn)" = "$current" || { echo "not updated"; exit 1; }
su tester -c "reborn update" | grep -F "no newer version"
echo "--- ok"
