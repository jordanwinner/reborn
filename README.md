# reborn

Bring your Linux session back after any crash, power cut or forced shutdown: your apps, windows, screens and workspaces, the way you left them.

> 🇫🇷 Retrouvez votre session Linux telle que vous l'aviez laissée, après n'importe quel crash, coupure de courant ou arrêt forcé.

**Status: early development.** Nothing to install yet; follow the milestones below.

## Why

Windows restarts registered apps after an update or a sign-out, but only apps that opt in, and not reliably after a power cut. Linux desktops mostly restore nothing after a crash, and Wayland only got a session-management protocol in 2026. reborn aims to do better, on every distribution and desktop:

- works for every app, without the app having to opt in
- survives a power cut: the session is saved continuously and written atomically
- puts each window back on the right screen and workspace, and inside the visible area if a screen is gone
- transparent: see and choose what will be restored before it happens
- private by default: password managers, private browsing and root processes are never restored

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
