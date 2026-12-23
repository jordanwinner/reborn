# Start reborn with the graphical session of every user. Where systemd is not the init
# system, the autostart entry in /etc/xdg/autostart does it instead.
if command -v systemctl >/dev/null 2>&1; then
    systemctl --global enable reborn.service
fi
if [ "$1" -eq 1 ]; then
    reborn banner
    echo "reborn starts with your next session. GNOME: log out and back in, then run"
    echo "  gnome-extensions enable reborn@pro1gramer-hic.github.io"
    echo "To be asked about updates when the machine starts: reborn update --on"
fi
