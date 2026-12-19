# reborn

Bring your Linux session back after any crash, power cut or forced shutdown: your apps, windows, screens and workspaces, the way you left them.

> 🇫🇷 Retrouvez votre session Linux telle que vous l'aviez laissée, après n'importe quel crash, coupure de courant ou arrêt forcé.

**Status: early development.** Version 0.0.1 can be installed to try it; expect rough edges until 0.1.0.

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

reborn then starts with every graphical session. On GNOME, log out and back in once, then run `gnome-extensions enable reborn@pro1gramer-hic.github.io`.

To remove it, see [Uninstall](docs/uninstall.md).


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
| M5 | native packages and v0.1.0 |

## Development

```sh
cargo test
cargo clippy --all-targets
```

Every change goes through tests first, and the CI rejects warnings, dead code and unused dependencies.

## License

[GPL-3.0-or-later](LICENSE)
