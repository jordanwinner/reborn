# reborn

Recupera tu sesión de Linux tras cualquier fallo, corte de luz o apagado forzado: tus aplicaciones, ventanas, pantallas y espacios de trabajo, tal como los dejaste.

> 🇬🇧 Bring your Linux session back after any crash, power cut or forced shutdown: your apps, windows, screens and workspaces, the way you left them. [Read in English](../README.md)

![reborn recuperando una sesión después de un corte de luz](demo.gif)

<sub>Grabado por la CI en una pantalla virtual: `.github/workflows/demo.yml`.</sub>

**Estado: aún en fase temprana, pero usable.** La versión 0.1.0 es la primera pensada para el uso diario. Por favor, [cuéntanos](https://github.com/pro1gramer-hic/reborn/issues) qué no vuelve como debería.

## Instalar

### Debian, Ubuntu y sus derivados

amd64 y arm64, cualquier versión que siga recibiendo soporte:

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

La huella de la clave que firma el repositorio es `000C E354 19BB DF49 A038  8277 7A89 DD1A 1788 20E7`.

### Fedora

Fedora 43 y posteriores, x86_64 y aarch64, desde [COPR](https://copr.fedorainfracloud.org/coprs/god-h1c/reborn/):

```sh
sudo dnf copr enable god-h1c/reborn
sudo dnf install reborn
```

### Arch Linux

Los paquetes `reborn` y `reborn-bin` están de camino a AUR. Mientras tanto, compila uno desde [`dist/aur`](../dist/aur) con `makepkg -si` y después actívalo para tu usuario: `systemctl --user enable reborn.service`.

### Después de instalar

reborn se inicia entonces con cada sesión gráfica. En GNOME, cierra sesión y vuelve a iniciarla una vez, y después ejecuta `gnome-extensions enable reborn@pro1gramer-hic.github.io`.

Para eliminarlo, consulta [Desinstalar](uninstall.md).

## Uso

No hay nada que hacer: reborn guarda la sesión cada vez que una ventana se abre, se mueve o se cierra. Tras un fallo, un corte de luz o un apagado forzado, la recupera cuando vuelves a iniciar sesión. Una sesión que cerraste correctamente no se restaura.

Para ver qué sabe y qué haría:

```sh
reborn status              # la sesión, la última instantánea, la cuarentena
reborn list                # las aplicaciones de la última instantánea
reborn restore --dry-run   # qué iniciaría una restauración y dónde pondría cada ventana
reborn restore             # restaurar ahora la última instantánea
reborn forget              # borrar las instantáneas, el registro de restauración y la cuarentena
reborn update              # actualizar reborn si hay una versión más reciente, después de preguntarte
```

Para que la pregunta aparezca sola, en el primer terminal que abras después de cada arranque del equipo, ejecuta una vez `reborn update --on` (bash y zsh). `reborn update --off` lo detiene. reborn sigue sin tocar la red: lee lo que APT o DNF ya saben, y son ellos los que instalan la actualización, con `sudo`, solo si dices que sí.

Si el equipo vuelve a caer mientras se está restaurando una aplicación, esa aplicación se pone en cuarentena. No se vuelve a restaurar hasta que ejecutes `reborn forget`.

## Escritorios

| Escritorio | Aplicaciones | Ventanas colocadas |
|---|---|---|
| X11: Xfce, MATE, Cinnamon, i3, Openbox… | ✓ | pantalla, posición, tamaño, espacio de trabajo, maximizada |
| sway | ✓ | espacio de trabajo; posición y tamaño de las ventanas flotantes |
| Hyprland | ✓ | espacio de trabajo; posición y tamaño de las ventanas flotantes |
| KDE Plasma (KWin, Wayland) | ✓ | pantalla, posición, tamaño, espacio de trabajo, maximizada |
| GNOME (Wayland), con la extensión de reborn | ✓ | pantalla, posición, tamaño, espacio de trabajo, maximizada |
| otros compositores wlroots (Wayfire, river, labwc…) | ✓ | solo maximizadas: su protocolo no permite más |

## Por qué

Windows reinicia las aplicaciones registradas después de una actualización o de cerrar sesión, pero solo las que aceptan participar, y no de forma fiable tras un corte de luz. Los escritorios de Linux, en su mayoría, no restauran nada tras un fallo, y Wayland no tuvo un protocolo de gestión de sesiones hasta 2026. reborn pretende hacerlo mejor, en todas las distribuciones y escritorios:

- funciona con todas las aplicaciones, sin que cada aplicación tenga que aceptar participar
- sobrevive a un corte de luz: la sesión se guarda de forma continua y se escribe de forma atómica
- vuelve a poner cada ventana en la pantalla y el espacio de trabajo correctos, y dentro del área visible si falta una pantalla
- transparente: puedes ver y elegir qué se restaurará antes de que ocurra
- privado por defecto: los gestores de contraseñas, los autenticadores, Tor Browser, la navegación privada y los procesos de root nunca se restauran; las líneas de comandos nunca se guardan, y los títulos de las ventanas solo en el caso de los navegadores y editores que los necesitan

## Principios

- un binario pequeño en Rust, sin runtime, orientado a eventos (0 % de CPU en reposo)
- nunca se ejecuta como root, nunca toca la red, relanza las aplicaciones solo a través de sus archivos `.desktop` instalados
- degradación honesta: si un escritorio no permite colocar ventanas, reborn aun así relanza las aplicaciones y lo dice
- paquetes nativos (`.deb`, `.rpm`, AUR), se instalan una vez y te olvidas

## Hoja de ruta

| Hito | Alcance |
|---|---|
| M0 | repositorio, CI, esqueleto del proyecto |
| M1 | instantánea y restauración de la sesión en X11 |
| M2 | Wayland: Sway, Hyprland, KDE Plasma |
| M3 | GNOME (extensión de Shell) |
| M4 | adaptadores de aplicaciones: terminales, editores, navegadores ([guía](adapters.md)) |
| M5 | paquetes nativos, auditoría de seguridad y v0.1.0 |
| M6 | colaboradores: guías, buenos primeros issues, paquetes para distribuciones |

## Contribuir

Las contribuciones son bienvenidas. Un escritorio o una aplicación que no vuelve bien, un paquete para tu distribución, una corrección: empieza por [CONTRIBUTING.md](../CONTRIBUTING.md). Todas las personas que participan siguen el [código de conducta](../CODE_OF_CONDUCT.md). Un fallo de seguridad se comunica de forma privada, como explica [SECURITY.md](../SECURITY.md).

```sh
cargo test
cargo clippy --all-targets
```

Cada cambio pasa primero por las pruebas, y la CI rechaza los avisos, el código muerto y las dependencias sin usar.

## Colaboradores

Gracias a todas las personas que hacen reborn mejor:

- [@vashisht-k](https://github.com/vashisht-k): la primera contribución externa, los comandos correctamente entrecomillados en la vista previa ([#83](https://github.com/pro1gramer-hic/reborn/pull/83)) y los caracteres de control ocultos mostrados como texto ([#84](https://github.com/pro1gramer-hic/reborn/pull/84))
- [@yxvsef](https://github.com/yxvsef): la traducción al español del README ([#102](https://github.com/pro1gramer-hic/reborn/pull/102))
- [@foundhack](https://github.com/foundhack): MATE Terminal vuelve en sus carpetas ([#105](https://github.com/pro1gramer-hic/reborn/pull/105)), los paneles y el escritorio quedan fuera de la instantánea en X11 ([#106](https://github.com/pro1gramer-hic/reborn/pull/106))

## Licencia

[GPL-3.0-or-later](../LICENSE)
