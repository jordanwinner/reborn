# Security

reborn runs in every session of its users, reads their windows and starts their applications again. A flaw in it matters, and reports are welcome.

## Reporting a vulnerability

Please report it privately, never in a public issue:

**[Report a vulnerability](https://github.com/pro1gramer-hic/reborn/security/advisories/new)** (GitHub private vulnerability reporting).

Say what an attacker can do, from where, and how to reproduce it. A proof of concept helps. You will get an answer within a week. Once a fix is released, the advisory is published and you are credited, unless you would rather not be. A CVE is requested when the flaw deserves one.

## Supported versions

Only the latest release gets security fixes, until 1.0.

## What reborn promises

These are the promises a report can show broken:

- **It never runs a saved command line.** An application comes back only through the `Exec` of its installed desktop entry. The only argument reborn ever adds is a terminal's folder, in one argument.
- **It never saves a command line.** Window titles are saved only for the browsers and editors that need them to find their windows again.
- **Password managers, authenticators, Tor Browser and private browsing windows are never saved.**
- **It never runs as root.** Processes of root and of other users are never saved.
- **Its files are its own:**
  - its state files are read only when they belong to the user, cannot be changed by others and are no links;
  - they are written atomically.
- **It believes only the compositor:**
  - a socket is used only when its server runs as the user;
  - on the session bus, only KWin itself or GNOME Shell itself is believed.
- **Its GNOME extension keeps sandboxed applications out.** Flatpak and Snap applications cannot read or move windows through it.
- **It never touches the network.** `reborn update` reads what APT or DNF already knows.
- **It never updates itself without a yes.** The package manager that installed reborn does it, through `sudo`, and checks the signature.

## Releases

Packages, the APT repository and the checksums of every release are signed with this key:

```
000C E354 19BB DF49 A038  8277 7A89 DD1A 1788 20E7
```

The public key is in [`dist/apt/reborn.asc`](dist/apt/reborn.asc) and at https://pro1gramer-hic.github.io/reborn/reborn.asc. To check a release:

```sh
gpg --import reborn.asc
gpg --verify SHA256SUMS.asc SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
```

Only version tags can reach the signing key: it lives in a GitHub environment open to them alone.
