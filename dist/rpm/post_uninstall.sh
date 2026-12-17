# The package holds its files but not the folders made for them alone, which
# cargo-generate-rpm cannot declare: remove those folders once empty.
if [ "$1" -eq 0 ]; then
    for dir in /usr/share/gnome-shell/extensions/reborn@pro1gramer-hic.github.io \
        /usr/share/doc/reborn /usr/share/licenses/reborn; do
        rmdir "$dir" 2>/dev/null || :
    done
fi
