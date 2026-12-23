#!/bin/sh
# Builds the AUR package in $1 (reborn or reborn-bin) on a fresh Arch Linux, as root
# handing the build to an unprivileged user, then checks it with namcap, installs it,
# and checks what it puts in place and what it leaves behind. The sources it needs must
# already sit next to the PKGBUILD: the tag they come from does not exist yet.
set -eu
pkg=$1
ext=/usr/share/gnome-shell/extensions/reborn@pro1gramer-hic.github.io
completions="/usr/share/bash-completion/completions/reborn
    /usr/share/zsh/site-functions/_reborn
    /usr/share/fish/vendor_completions.d/reborn.fish"

pacman -Syu --noconfirm --needed base-devel namcap rust >/dev/null
useradd -m builder
work=/home/builder/$pkg
cp -r "dist/aur/$pkg" "$work"
cp dist/aur/reborn.install "$work/"
cp sources/* "$work/"
chown -R builder "$work"
su builder -c "cd $work && makepkg --noconfirm --skipchecksums"

namcap "$work/PKGBUILD"
package=$(ls "$work"/"$pkg"-[0-9]*.pkg.tar.zst)
namcap "$package"

out=$(pacman -U --noconfirm "$package" 2>&1) || { echo "$out"; exit 1; }
echo "$out"
echo "$out" | grep -q "██████╗ ███████╗" || { echo "no banner at install"; exit 1; }
echo "$out" | grep -q "systemctl --user enable reborn.service" || { echo "no word on the service"; exit 1; }
reborn --version
for path in /usr/bin/reborn /usr/lib/systemd/user/reborn.service \
    /etc/xdg/autostart/reborn.desktop "$ext/extension.js" "$ext/metadata.json" \
    /usr/share/licenses/"$pkg"/LICENSE $completions; do
    [ -f "$path" ] || { echo "missing: $path"; pacman -Ql "$pkg"; exit 1; }
done

pacman -R --noconfirm "$pkg"
for path in /usr/bin/reborn /usr/lib/systemd/user/reborn.service \
    /etc/xdg/autostart/reborn.desktop "$ext" /usr/share/licenses/"$pkg" $completions; do
    if [ -e "$path" ]; then echo "left behind: $path"; exit 1; fi
done
echo "--- ok"
