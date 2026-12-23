# Adapters

reborn starts every application again through the `Exec` of its installed desktop entry, without the field codes (`%f`, `%U`…) and without the arguments it had when it was saved. A command line can hold a file name, a token or a URL, so reborn never saves it.

Most applications need nothing more: reborn starts them once and gives their new windows the saved places, in order. Some applications do better on their own, or need one more piece of information. This guide lists them.

## Terminals

A terminal comes back with its working folder: for a terminal of the table below, the snapshot keeps the folder each of its shells was working in. Only the shells it started itself count, only those of the user, oldest first.

On restore, the terminal is started once per saved window, each time with the option of the table and its folder, for example `kitty --directory=/home/ash/projects`. This option is the only argument reborn ever adds to an `Exec`. A folder that no longer exists is left out, and the terminal opens where it would by default.

| Desktop entry | Option | Terminal |
|---|---|---|
| `Alacritty.desktop` | `--working-directory=` | Alacritty |
| `com.mitchellh.ghostty.desktop` | `--working-directory=` | Ghostty |
| `foot.desktop` | `--working-directory=` | foot |
| `kitty.desktop` | `--directory=` | kitty |
| `mate-terminal.desktop` | `--working-directory=` | MATE Terminal |
| `org.codeberg.dnkl.foot.desktop` | `--working-directory=` | foot, newer entry |
| `org.gnome.Console.desktop` | `--working-directory=` | GNOME Console |
| `org.gnome.Ptyxis.desktop` | `--working-directory=` | Ptyxis |
| `org.gnome.Terminal.desktop` | `--working-directory=` | GNOME Terminal |
| `org.kde.konsole.desktop` | `--workdir=` | Konsole |
| `qterminal.desktop` | `--workdir=` | QTerminal |
| `xfce4-terminal.desktop` | `--working-directory=` | Xfce Terminal |

What runs in the shell (an editor, a build, an SSH session) is not started again: running it twice could do harm.

## Applications that reopen their own windows

Editors and browsers already keep their session and bring it back when they are started without a path or a page:

- **Visual Studio Code and VSCodium** save their windows each time one loses focus, so their state survives a power cut, and reopen every folder when `window.restoreWindows` is `all`, the default.
- **Firefox and its forks** write their session store every few seconds and restore it after a crash. If they crash again soon after, they show a page that asks first.
- **Chromium and its forks** restore their tabs when "Continue where you left off" is chosen in their settings, and offer a "Restore pages" button otherwise.

reborn does not do it a second time. It starts each of these applications once, whatever its number of windows, with no path or page to open, and never opens a tab or a folder itself.

These applications reopen their windows in their own order. So reborn gives a window the place of the saved window with the same title, for example `main.rs — reborn — Visual Studio Code`, and nothing else. A window still loading is looked at again when its title changes. A window whose title matches no saved window stays where the application put it.

| Desktop entries | Application |
|---|---|
| `code.desktop`, `code_code.desktop`, `com.visualstudio.code.desktop` | Visual Studio Code |
| `code-insiders.desktop` | Visual Studio Code Insiders |
| `code-oss.desktop` | Code - OSS |
| `codium.desktop`, `codium_codium.desktop`, `com.vscodium.codium.desktop` | VSCodium |
| `firefox.desktop`, `firefox_firefox.desktop`, `org.mozilla.firefox.desktop` | Firefox |
| `firefox-esr.desktop` | Firefox ESR |
| `librewolf.desktop`, `io.gitlab.librewolf-community.desktop` | LibreWolf |
| `chromium.desktop`, `chromium-browser.desktop`, `chromium_chromium.desktop`, `org.chromium.Chromium.desktop` | Chromium |
| `google-chrome.desktop`, `com.google.Chrome.desktop` | Google Chrome |
| `brave-browser.desktop`, `com.brave.Browser.desktop` | Brave |
| `microsoft-edge.desktop`, `com.microsoft.Edge.desktop` | Microsoft Edge |
| `vivaldi-stable.desktop`, `com.vivaldi.Vivaldi.desktop` | Vivaldi |

Private browsing windows are never saved, whatever the browser.

## Adding an adapter

An adapter is one line in a table of the source, with its tests:

1. **A terminal**: add its desktop entry, without `.desktop`, and its option to `TERMINALS` in `src/terminal.rs`. The option must take the folder in the same argument, after an `=`.
2. **An application that reopens its own windows**: add its desktop entry, without `.desktop`, to `REOPENING` in `src/reopening.rs`. Check first that it restores its windows after a `kill -9`, not only after a clean quit, when started with no arguments.
3. Add the entry to the table of this guide: `cargo test` fails until every entry of the source is in it.

Write the test first, then the line: see [Development](../README.md#development).
