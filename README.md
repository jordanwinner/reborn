# reborn

Bring your Linux session back after any crash, power cut or forced shutdown: your apps, windows, screens and workspaces, the way you left them.

> 🇫🇷 Retrouvez votre session Linux telle que vous l'aviez laissée, après n'importe quel crash, coupure de courant ou arrêt forcé. [Lire en français](docs/README.fr.md)
> [Leer en español](docs/README.es.md)

![reborn bringing a session back after a power cut](docs/demo.gif)

<sub>Recorded by the CI on a virtual screen: `.github/workflows/demo.yml`.</sub>

**Status: early but usable.** Version 0.1.0 is the first one meant for daily use. Please [report](https://github.com/pro1gramer-hic/reborn/issues) what does not come back right.

## Install

### Debian, Ubuntu and their derivatives

amd64 and arm64, any release still supported:

```sh
sudo install -d -m 755 /etc/apt/keyrings
curl -fsSL https://pro1gramer-hic.github.io/reborn/reborn.asc | sudo tee /etc/apt/keyrings/reborn.asc >/dev/null
sudo tee /etc/apt/sources.list.d/reborn.sources >/dev/null <<'EOF'
Types: deb
URIs: https://pro1gramer-hic.github.io/reborn
Suites: stable
Components: main
Signed-By: /etc/apt/keyrings/reborn.asc
EOF
sudo apt update
sudo apt install reborn
```

The key that signs the repository has the fingerprint `000C E354 19BB DF49 A038  8277 7A89 DD1A 1788 20E7`.

### Fedora

Fedora 43 and later, x86_64 and aarch64, from [COPR](https://copr.fedorainfracloud.org/coprs/god-h1c/reborn/):

```sh
sudo dnf copr enable god-h1c/reborn
sudo dnf install reborn
```

### Arch Linux

The `reborn` and `reborn-bin` packages are on their way to the AUR. Until then, build one from [`dist/aur`](dist/aur) with `makepkg -si`, then enable it for your user: `systemctl --user enable reborn.service`.

### After installing

reborn then starts with every graphical session. On GNOME, log out and back in once, then run `gnome-extensions enable reborn@pro1gramer-hic.github.io`.

To remove it, see [Uninstall](docs/uninstall.md).


## Use

There is nothing to do: reborn saves the session each time a window opens, moves or closes. After a crash, a power cut or a forced shutdown, it brings the session back when you log in again. A session you closed properly is not restored.

To see what it knows, and what it would do:

```sh
reborn status              # the session, the last snapshot, the quarantine
reborn list                # the applications of the last snapshot
reborn restore --dry-run   # what a restore would start, and where it would put each window
reborn restore             # restore the last snapshot now
reborn forget              # erase the snapshots, the restore journal and the quarantine
reborn update              # update reborn if there is a newer version, after asking
```

To be asked by itself, in the first terminal you open after each start of the machine, run `reborn update --on` once (bash and zsh). `reborn update --off` stops it. reborn itself still never touches the network: it reads what APT or DNF already knows, and they install the update, with `sudo`, only if you say yes.

If the machine goes down again while an application is being restored, that application is put in quarantine. It is not restored any more, until `reborn forget`.

## Desktops

| Desktop | Applications | Windows placed |
|---|---|---|
| X11: Xfce, MATE, Cinnamon, i3, Openbox… | ✓ | screen, place, size, workspace, maximized |
| sway | ✓ | workspace; place and size of floating windows |
| Hyprland | ✓ | workspace; place and size of floating windows |
| KDE Plasma (KWin, Wayland) | ✓ | screen, place, size, workspace, maximized |
| GNOME (Wayland), with the reborn extension | ✓ | screen, place, size, workspace, maximized |
| other wlroots compositors (Wayfire, river, labwc…) | ✓ | maximized only: their protocol allows no more |

## Why

Windows restarts registered apps after an update or a sign-out, but only apps that opt in, and not reliably after a power cut. Linux desktops mostly restore nothing after a crash, and Wayland only got a session-management protocol in 2026. reborn aims to do better, on every distribution and desktop:

- works for every app, without the app having to opt in
- survives a power cut: the session is saved continuously and written atomically
- puts each window back on the right screen and workspace, and inside the visible area if a screen is gone
- transparent: see and choose what will be restored before it happens
- private by default: password managers, authenticators, Tor Browser, private browsing and root processes are never restored; command lines are never saved, and window titles only for the browsers and editors that need them

## Principles

- one small Rust binary, no runtime, event-driven (0 % CPU when idle)
- never runs as root, never touches the network, relaunches apps only through their installed `.desktop` files
- honest degradation: if a desktop does not allow placing windows, reborn still relaunches the apps and says so
- native packages (`.deb`, `.rpm`, AUR), installed once and forgotten

## Roadmap

| Milestone | Scope |
|---|---|
| M0 | repository, CI, project skeleton |
| M1 | session snapshot and restore on X11 |
| M2 | Wayland: Sway, Hyprland, KDE Plasma |
| M3 | GNOME (Shell extension) |
| M4 | app adapters: terminals, editors, browsers ([guide](docs/adapters.md)) |
| M5 | native packages, security audit and v0.1.0 |
| M6 | contributors: guides, good first issues, distribution packages |

## Contributing

Contributions are welcome. A desktop or an application that comes back badly, a package for your distribution, a fix: start with [CONTRIBUTING.md](CONTRIBUTING.md). Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md). A security flaw is reported privately, as [SECURITY.md](SECURITY.md) explains.

```sh
cargo test
cargo clippy --all-targets
```

Every change goes through tests first, and the CI rejects warnings, dead code and unused dependencies.

## Contributors

Thank you to everyone who makes reborn better:

- [@vashisht-k](https://github.com/vashisht-k): the first outside contribution, commands quoted right in the preview ([#83](https://github.com/pro1gramer-hic/reborn/pull/83)), then hidden control characters shown as text ([#84](https://github.com/pro1gramer-hic/reborn/pull/84))
- [@yxvsef](https://github.com/yxvsef): the Spanish translation of the README ([#102](https://github.com/pro1gramer-hic/reborn/pull/102))
- [@foundhack](https://github.com/foundhack): MATE Terminal back in its folders ([#105](https://github.com/pro1gramer-hic/reborn/pull/105)), panels and the desktop left out of the snapshot on X11 ([#106](https://github.com/pro1gramer-hic/reborn/pull/106))

## License

[GPL-3.0-or-later](LICENSE)
