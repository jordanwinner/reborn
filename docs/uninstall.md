# Uninstall

Removing the package takes away everything reborn installed on the system. What it saved for each user stays in their home folder until they remove it: no package ever touches a home folder.

## 1. Each user, before the package goes

```sh
reborn update --off
systemctl --user disable --now reborn.service
gnome-extensions disable reborn@pro1gramer-hic.github.io
```

The first line takes back the line that `reborn update --on` added to your shell file, if you used it. The second one stops reborn now, in the open session, and no longer starts it with the next one. Without it, a reborn already running keeps running until logout, from a program that is no longer installed. The third line is for GNOME only.

In a session without systemd, reborn was started from `/etc/xdg/autostart`: logging out stops it.

## 2. The package

| System | Command | What stays |
|---|---|---|
| Debian, Ubuntu | `sudo apt purge reborn` | nothing; `apt remove` keeps `/etc/xdg/autostart/reborn.desktop` until a purge |
| Fedora | `sudo dnf remove reborn` | `/etc/xdg/autostart/reborn.desktop.rpmsave`, only if you had changed that file |
| Arch Linux | `sudo pacman -Rns reborn`, or `reborn-bin` | `/etc/xdg/autostart/reborn.desktop.pacsave`, only if you had changed that file |

On Debian, Ubuntu and Fedora, the removal also disables the service for every user (`systemctl --global disable`). The CI installs and removes each package on a fresh system and fails if anything is left behind.

To stop getting updates, remove the repository too:

```sh
# Debian, Ubuntu
sudo rm /etc/apt/sources.list.d/reborn.sources /etc/apt/keyrings/reborn.asc
# Fedora
sudo dnf copr remove god-h1c/reborn
```

## 3. What reborn saved, for each user

Everything is in `~/.local/state/reborn`, or `$XDG_STATE_HOME/reborn` when that variable is set:

| File | What it holds |
|---|---|
| `snapshots/` | the last snapshots of the session: applications, window titles and places, working folders |
| `restore.json` | the applications started by the last restore |
| `quarantine.json` | the applications no longer restored because the machine went down while they started |
| `session.json` | whether the last session ended properly |
| `daemon.lock`, `welcomed`, `asked` | the lock of the running daemon, whether the banner was shown, and the last start of the machine after which an update was offered |

`reborn forget` erases the snapshots, the journal and the quarantine, while reborn is still installed. To remove everything:

```sh
rm -rf ~/.local/state/reborn
```

Do it if you may install reborn again later: a session that was still running when reborn was removed would otherwise look cut off, and come back at the next start.
