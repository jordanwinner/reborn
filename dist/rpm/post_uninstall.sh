# The package holds the files of the GNOME Shell extension but not their folder, which
# cargo-generate-rpm cannot declare: remove it once empty.
if [ "$1" -eq 0 ]; then
    rmdir /usr/share/gnome-shell/extensions/reborn@pro1gramer-hic.github.io 2>/dev/null || :
fi
