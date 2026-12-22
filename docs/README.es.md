# reborn

Recupera tu sesión de Linux tras cualquier fallo, corte de luz o apagado forzado: tus aplicaciones, ventanas, pantallas y espacios de trabajo, tal como los dejaste.

> 🇬🇧 Bring your Linux session back exactly as you left it, after any crash, power cut or forced shutdown. [Read in English](../README.md)

![reborn recuperando una sesión después de un corte de luz](demo.gif)

<sub>Grabado en CI por la propia prueba de extremo a extremo: una sesión automatizada se termina con `kill -9` y después la restaura el siguiente inicio de sesión. Nada está escenificado.</sub>

**Estado: aún en fase temprana, pero usable.** La versión 0.1.0 es la primera pensada para el uso diario. [Cuéntanos](https://github.com/pro1gramer-hic/reborn/issues) qué no vuelve como debería, por favor.

## Instalar

### Debian, Ubuntu y derivados

amd64 y arm64, cualquier versión que siga recibiendo soporte:

```sh
sudo apt-get install -y wget gpg
wget -qO- https://pro1gramer-hic.github.io/reborn/apt/reborn-archive-keyring.asc \
  | gpg --dearmor \
  | sudo tee /usr/share/keyrings/reborn-archive-keyring.gpg > /dev/null
cat <<'EOF' | sudo tee /etc/apt/sources.list.d/reborn.sources
Types: deb
URIs: https://pro1gramer-hic.github.io/reborn/apt
Suites: stable
Components: main
Architectures: amd64 arm64
Signed-By: /usr/share/keyrings/reborn-archive-keyring.gpg
EOF
sudo apt-get update && sudo apt-get install -y reborn
```

### Fedora, openSUSE y otras distribuciones RPM

```sh
# Fedora
sudo dnf copr enable pro1gramer-hic/reborn
sudo dnf install reborn

# openSUSE
sudo zypper addrepo https://download.opensuse.org/repositories/home:/pro1gramer-hic/openSUSE_Tumbleweed/home:pro1gramer-hic.repo
sudo zypper install reborn
```

### Arch Linux

`reborn-bin` está en AUR:

```sh
yay -S reborn-bin   # o paru -S reborn-bin
```

### Desde el código fuente

Rust 1.85 o más reciente. `cargo install` instala el binario en `~/.cargo/bin`, que tiene que estar en tu `PATH`:

```sh
cargo install --git https://github.com/pro1gramer-hic/reborn --locked reborn
```

Después, una sola vez:

```sh
reborn install
```

`reborn install` registra el servicio de systemd por usuario, la entrada de inicio automático y, en GNOME, la extensión de Shell. Cierra sesión y vuelve a iniciarla una vez para que tu escritorio los cargue. Para eliminar todo, consulta [uninstall.md](uninstall.md).

## Uso

No hay nada que hacer: reborn guarda la sesión cada vez que una ventana se abre, se mueve o se cierra. Tras un fallo o un corte de luz, el siguiente inicio de sesión la restaura, a los pocos segundos.

Para ver qué sabe y qué haría:

```sh
reborn status              # la sesión, la última instantánea y la cuarentena
reborn list                # las aplicaciones de la última instantánea
reborn restore --dry-run   # qué iniciaría una restauración y dónde pondría cada ventana
reborn restore             # restaurar ahora la última instantánea
reborn forget              # borrar las instantáneas, el registro de restauración y la cuarentena
```

Si el equipo vuelve a caer mientras se está restaurando una aplicación, esa aplicación se pone en cuarentena y no se relanzará en el siguiente inicio de sesión. `reborn forget` limpia la cuarentena.

## Escritorios

| Escritorio | Aplicaciones | Ventanas colocadas |
|---|---|---|
| X11: Xfce, MATE, Cinnamon, i3, Openbox… | ✓ | pantalla, posición, tamaño, espacio de trabajo, maximizada |
| sway | ✓ | espacio de trabajo; posición y tamaño de las ventanas flotantes |
| Hyprland | ✓ | espacio de trabajo; posición y tamaño de las ventanas flotantes |
| KDE Plasma (KWin, Wayland) | ✓ | pantalla, posición, tamaño, escritorio virtual, maximizada |
| GNOME (Wayland), con la extensión de reborn | ✓ | pantalla, posición, tamaño, espacio de trabajo, maximizada |
| otros compositores wlroots (Wayfire, river, labwc…) | ✓ | solo maximizadas: su protocolo no permite más |

## Por qué

Windows reinicia las aplicaciones registradas después de una actualización o de cerrar sesión, pero solo las que aceptan participar, y no realmente donde estaban. macOS reabre las ventanas que tenías al cerrar sesión, pero nada sobrevive a un fallo. En Linux no hay un equivalente: tras un corte de luz, reabres todo a mano e intentas recordar dónde estaba todo. reborn lo hace por ti:

- funciona con todas las aplicaciones, sin que cada aplicación tenga que optar por ello
- sobrevive a un corte de luz: la sesión se guarda de forma continua y se escribe de forma atómica
- vuelve a poner cada ventana en la pantalla y el espacio de trabajo correctos, y dentro del área visible si falta una pantalla
- transparente: puedes ver y elegir qué se restaurará antes de que ocurra
- privado por defecto: los gestores de contraseñas, los autenticadores, Tor Browser, la navegación privada y los procesos de root nunca se guardan

## Principios

- un binario pequeño en Rust, sin runtime, orientado a eventos (0 % de CPU en reposo)
- nunca se ejecuta como root, nunca toca la red, relanza las aplicaciones solo a través de sus archivos `.desktop` instalados
- degradación honesta: si un escritorio no permite colocar ventanas, reborn aun así relanza las aplicaciones y lo dice
- paquetes nativos (`.deb`, `.rpm`, AUR): se instalan una vez y te olvidas

## Hoja de ruta

| Hito | |
|---|---|
| M0: instantánea y restauración en X11, con colocación de ventanas | ✅ hecho |
| M1: servicio de systemd, inicio automático, cuarentena y vista previa | ✅ hecho |
| M2: adaptadores para sway e Hyprland | ✅ hecho |
| M3: empaquetado nativo (.deb, .rpm, AUR) y extensión de GNOME | ✅ hecho |
| M4: adaptador para KDE Plasma (KWin) | 🔨 en curso |
| M5: más adaptadores de escritorio: consulta la [guía de adaptadores](adapters.md) | ⏳ previsto |
| M6: documentación, traducciones y la versión 1.0 | 🔨 en curso |

## Contribuir

Las contribuciones son bienvenidas: adaptadores para nuevos escritorios, empaquetado para tu distribución, traducciones, correcciones de errores. Empieza por la [guía de contribución](../CONTRIBUTING.md) y el [código de conducta](../CODE_OF_CONDUCT.md); para problemas de seguridad, consulta [SECURITY.md](../SECURITY.md).

```sh
cargo test
cargo clippy --all-targets -- -D warnings
```

Cada cambio incluye pruebas: las de comportamiento en `tests/`, las de componentes junto al código.

## Colaboradores

Gracias a [@vashisht-k](https://github.com/vashisht-k) por la primera contribución externa: los comandos aparecen correctamente entrecomillados en la vista previa ([#83](https://github.com/pro1gramer-hic/reborn/pull/83)).

## Licencia

[GPL-3.0-or-later](../LICENSE)
