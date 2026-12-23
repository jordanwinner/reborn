# reborn

Retrouvez votre session Linux après n'importe quel crash, coupure de courant ou arrêt forcé : vos applications, fenêtres, écrans et espaces de travail, tels que vous les aviez laissés.

> 🇬🇧 Bring your Linux session back after any crash, power cut or forced shutdown: your apps, windows, screens and workspaces, the way you left them. [Read in English](../README.md)

![reborn rétablit une session après une coupure de courant](demo.gif)

<sub>Enregistré par la CI sur un écran virtuel : `.github/workflows/demo.yml`.</sub>

**État : jeune, mais utilisable.** La version 0.1.0 est la première prévue pour un usage quotidien. Merci de [signaler](https://github.com/pro1gramer-hic/reborn/issues) ce qui ne revient pas correctement.

## Installation

### Debian, Ubuntu et leurs dérivées

amd64 et arm64, toute version encore maintenue :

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

La clé qui signe le dépôt a pour empreinte `000C E354 19BB DF49 A038  8277 7A89 DD1A 1788 20E7`.

### Fedora

Fedora 43 et suivantes, x86_64 et aarch64, depuis [COPR](https://copr.fedorainfracloud.org/coprs/god-h1c/reborn/) :

```sh
sudo dnf copr enable god-h1c/reborn
sudo dnf install reborn
```

### Arch Linux

Les paquets `reborn` et `reborn-bin` arriveront bientôt sur l'AUR. En attendant, construisez-en un depuis [`dist/aur`](../dist/aur) avec `makepkg -si`, puis activez-le pour votre utilisateur : `systemctl --user enable reborn.service`.

### Après l'installation

reborn démarre ensuite avec chaque session graphique. Sous GNOME, déconnectez-vous et reconnectez-vous une fois, puis lancez `gnome-extensions enable reborn@pro1gramer-hic.github.io`.

Pour le retirer, voir [Désinstaller](uninstall.md).

## Utilisation

Il n'y a rien à faire : reborn enregistre la session chaque fois qu'une fenêtre s'ouvre, se déplace ou se ferme. Après un crash, une coupure de courant ou un arrêt forcé, il rétablit la session à votre prochaine connexion. Une session que vous avez fermée normalement n'est pas restaurée.

Pour voir ce qu'il sait et ce qu'il ferait :

```sh
reborn status              # la session, le dernier instantané, la quarantaine
reborn list                # les applications du dernier instantané
reborn restore --dry-run   # ce qu'une restauration lancerait, et où elle placerait chaque fenêtre
reborn restore             # restaurer maintenant le dernier instantané
reborn forget              # effacer les instantanés, le journal de restauration et la quarantaine
reborn update              # mettre reborn à jour s'il existe une version plus récente, après vous l'avoir demandé
```

Pour que la question soit posée d'elle-même, dans le premier terminal ouvert après chaque démarrage de la machine, lancez une fois `reborn update --on` (bash et zsh). `reborn update --off` l'arrête. reborn ne touche toujours pas au réseau : il lit ce qu'APT ou DNF sait déjà, et ce sont eux qui installent la mise à jour, avec `sudo`, seulement si vous dites oui.

Si la machine s'arrête de nouveau pendant la restauration d'une application, cette application est mise en quarantaine. Elle n'est plus restaurée, jusqu'à `reborn forget`.

## Bureaux

| Bureau | Applications | Fenêtres replacées |
|---|---|---|
| X11 : Xfce, MATE, Cinnamon, i3, Openbox… | ✓ | écran, position, taille, espace de travail, maximisée |
| sway | ✓ | espace de travail ; position et taille des fenêtres flottantes |
| Hyprland | ✓ | espace de travail ; position et taille des fenêtres flottantes |
| KDE Plasma (KWin, Wayland) | ✓ | écran, position, taille, espace de travail, maximisée |
| GNOME (Wayland), avec l'extension reborn | ✓ | écran, position, taille, espace de travail, maximisée |
| autres compositeurs wlroots (Wayfire, river, labwc…) | ✓ | maximisée seulement : leur protocole ne permet pas plus |

## Pourquoi

Windows relance les applications enregistrées après une mise à jour ou une déconnexion, mais seulement celles qui le demandent, et pas de façon fiable après une coupure de courant. La plupart des bureaux Linux ne restaurent rien après un crash, et Wayland n'a un protocole de gestion de session que depuis 2026. reborn veut faire mieux, sur toutes les distributions et tous les bureaux :

- fonctionne avec toutes les applications, sans qu'elles aient à le prévoir
- survit à une coupure de courant : la session est enregistrée en continu et écrite de façon atomique
- remet chaque fenêtre sur le bon écran et le bon espace de travail, et dans la zone visible si un écran a disparu
- transparent : voyez et choisissez ce qui sera restauré avant que cela n'arrive
- privé par défaut : les gestionnaires de mots de passe, les applications d'authentification, Tor Browser, la navigation privée et les processus root ne sont jamais restaurés ; les lignes de commande ne sont jamais enregistrées, et les titres des fenêtres ne le sont que pour les navigateurs et les éditeurs qui en ont besoin

## Principes

- un seul petit binaire Rust, sans environnement d'exécution, piloté par les événements (0 % de processeur au repos)
- ne tourne jamais en root, ne touche jamais au réseau, ne relance les applications que par leurs fichiers `.desktop` installés
- des limites annoncées honnêtement : si un bureau ne permet pas de placer les fenêtres, reborn relance quand même les applications et le dit
- des paquets natifs (`.deb`, `.rpm`, AUR), à installer une fois puis à oublier

## Feuille de route

| Étape | Contenu |
|---|---|
| M0 | dépôt, CI, squelette du projet |
| M1 | enregistrement et restauration de la session sous X11 |
| M2 | Wayland : Sway, Hyprland, KDE Plasma |
| M3 | GNOME (extension du Shell) |
| M4 | adaptateurs d'applications : terminaux, éditeurs, navigateurs ([guide](adapters.md)) |
| M5 | paquets natifs, audit de sécurité et v0.1.0 |
| M6 | contributeurs : guides, premiers tickets faciles, paquets pour les distributions |

## Contribuer

Les contributions sont les bienvenues. Un bureau ou une application qui revient mal, un paquet pour votre distribution, une correction : commencez par [CONTRIBUTING.md](../CONTRIBUTING.md). Toutes les personnes qui participent suivent le [code de conduite](../CODE_OF_CONDUCT.md). Une faille de sécurité se signale en privé, comme l'explique [SECURITY.md](../SECURITY.md).

```sh
cargo test
cargo clippy --all-targets
```

Chaque changement passe d'abord par les tests, et la CI refuse les avertissements, le code mort et les dépendances inutilisées.

## Contributeurs

Merci à toutes les personnes qui améliorent reborn :

- [@vashisht-k](https://github.com/vashisht-k) : la première contribution extérieure, des commandes correctement entre guillemets dans l'aperçu ([#83](https://github.com/pro1gramer-hic/reborn/pull/83)), puis les caractères de contrôle cachés affichés comme du texte ([#84](https://github.com/pro1gramer-hic/reborn/pull/84))
- [@yxvsef](https://github.com/yxvsef) : la traduction espagnole du README ([#102](https://github.com/pro1gramer-hic/reborn/pull/102))
- [@foundhack](https://github.com/foundhack) : MATE Terminal rouvert dans ses dossiers ([#105](https://github.com/pro1gramer-hic/reborn/pull/105)), les barres et le bureau laissés hors de l'instantané sous X11 ([#106](https://github.com/pro1gramer-hic/reborn/pull/106))

## Licence

[GPL-3.0-or-later](../LICENSE)
