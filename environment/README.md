# Environment — installable Mica Desktop configuration

The Mica Desktop environment from this project as an installable package:
theme, shell, taskbar, Start menu, file manager, GTK/KDE settings, default
apps, wallpaper and the four fixed desktop apps (**Task Manager** / Plasma
System Monitor, **VLC**, **Fotos** and **Kate**). Cleaned up so it can be
installed on any machine — personal paths, credentials and hardware-specific
settings are removed or replaced by placeholders.

Mica Desktop itself is a standalone Wayland desktop (compositor, shell, file
manager, Settings) by Brando Giuffrida, licensed under GPL-3.0-or-later. The
structure and build instructions are in the project root (`README.md`,
`build.sh`).

## Installation

```sh
git clone https://github.com/D4NNY-143/MicaKDE.git
cd MicaKDE/environment
./install.sh
```

The installer backs up anything it overwrites under
`~/.config/mica-desktop-backup-<timestamp>/`. After logging into a Mica
session, open Settings once; Mica loads the files on start.

## What is included

| File | Destination |
| --- | --- |
| `config/mica/mica.conf` | `~/.config/mica/mica.conf` — base settings (theme, night light, animations) |
| `config/mica/gaming.conf` | `~/.config/mica/gaming.conf` — DXVK/MangoHud/Proton options |
| `config/mica/themes/app-color.conf` | `~/.config/mica/themes/app-color.conf` — title bars in the app color |
| `config/Mica/mica-shell.conf` | `~/.config/Mica/mica-shell.conf` — shell theme, wallpaper, Start menu, taskbar, pinned apps |
| `config/Mica/mica-files.conf` | `~/.config/Mica/mica-files.conf` — file manager view |
| `config/gtk-3.0`, `config/gtk-4.0` | GTK settings (window buttons on the right) |
| `config/kdeglobals`, `katerc`, `konsolerc` | KDE application settings |
| `config/mimeapps.list` | Default apps (images, video, text, archives) |
| `config/fotosrc` | Fotos settings |
| `config/vlc/vlcrc` | VLC settings (no update check, no first-start privacy prompt) |
| `config/autostart/wl-clip-persist.desktop` | Clipboard persistence |
| `config/MangoHud/MangoHud.conf` | MangoHud overlay (GPU/VRAM/CPU/FPS) |
| `wallpapers/fish-oled-dark-4r.jpg` | Wallpaper |

`system/packages-explicit.txt` lists the explicitly installed packages as a
reference for rebuilding (it is not part of the installation).

## Desktop apps

These apps are part of the desktop and are pinned in the Start menu:

| App | Package | Configuration |
| --- | --- | --- |
| Task Manager | `plasma-systemmonitor` | none (system settings) |
| Video player | `vlc` | `config/vlc/vlcrc` |
| Image viewer | `fotos` (KDE Fotos; manual/Flatpak) — fallback: `gwenview` | `config/fotosrc` |
| Text editor | `kate` | `config/katerc` |

`system/services/setup.sh` installs `plasma-systemmonitor`, `vlc`, `kate` and
`gwenview` (the fallback image viewer); Fotos itself is a manual installation.

## Services (ClamAV, UFW, AdGuard Home, MangoHud)

Mica's Settings integrate system services. Details and commands are in
`system/services/README.md`; the optional setup script installs and enables
them:

```sh
sudo ./system/services/setup.sh
```

- **ClamAV** (`clamav`): on-access protection for `/home` through
  `clamav-daemon` and `clamav-clamonacc`; quarantine in `/root/quarantine`;
  signature updates through `clamav-freshclam`.
- **UFW** (`ufw`, `ufw-extras`): incoming DROP, outgoing ACCEPT, IPv6 on;
  rules are managed by Mica's firewall page.
- **AdGuard Home** (manual, `/opt/AdGuardHome`): DNS filter with Cloudflare
  DNS-over-TLS as upstream and the AdGuard DNS + AdAway filters. Credentials
  are **not** included and are entered once in Mica.
- **MangoHud** (`mangohud`, `lib32-mangohud`): overlay configuration, copied to
  `~/.config/MangoHud/` by `install.sh`. **ProtonPlus** is listed as a package
  only and has no configuration of its own.

## Greeter (login screen)

The login screen is the built-in **Mica greeter** (`mica-greeter`, built from
`source/greeter/`): **greetd** starts `mica-compositor` and the greeter as its
only client. No SDDM, no theme, no KWin and no Plasma Login Manager.
See `system/greeter/README.md`; install it after the desktop:

```sh
sudo ./system/greeter/install-greeter.sh
```

The login has two modes. The installer keeps an existing Plasma Login Manager
autologin by writing a greetd `[initial_session]` for that user, so the desktop
starts directly at boot. Without that block, the built-in greeter appears.
Switch modes by removing or adding the block in `/etc/greetd/config.toml`:

```toml
[initial_session]
command = "/usr/bin/mica-session"
user = "<user>"
```

## Password storage (keyring)

Apps such as **Discord**, Chrome and VS Code keep their sign-ins in the
desktop's Secret Service. The environment sets `secret-backend=gnome` in
`mica.conf`: Mica's session starts **GNOME Keyring** and the settings page
under **System → Password storage** shows its state.

```sh
sudo pacman -S --needed gnome-keyring        # install.sh warns when missing
sudo ./system/keyring/install-keyring-pam.sh # unlock it with the login password
```

The greeter installer does both automatically. For another login manager pass
`--pam-service sddm` (or `plasmalogin`). Details and troubleshooting:
`system/keyring/README.md`.

With autologin there is no password for PAM: use the **passwordless keyring**
(empty keyring password, stored unencrypted) instead:

```sh
environment/system/keyring/setup-passwordless.sh   # as your user, inside Mica
```

It sets `secret-backend=gnome`, starts GNOME Keyring in login mode with the
empty password, keeps PAM out, and verifies that Discord & Co. can store their
sign-ins without any prompt.

## Deliberately not included

- **Credentials** (AdGuard panel login from `mica.conf`), tokens, keys.
  The AdGuard settings themselves are documented in
  `system/services/adguard/README.md`.
- **Personal paths and app shortcuts**: absolute paths are replaced by
  `@HOME@`, `@DOWNLOAD@`, `@DOCUMENTS@` etc. and resolved during installation;
  the installer asks the XDG directories.
- **Desktop icon positions** (`[desktop-positions]`), since they depend on the
  installed apps.
- **`outputs.conf`** (monitors): Mica creates it automatically. An example is
  in `examples/outputs.conf`.
- **Personal autostarts** (for example Vibe/LeChat from `~/Programs`).

## Requirements

- Mica Desktop (see project), tested on CachyOS with Wayland
- Greeter: `greetd` (installed by `system/greeter/install-greeter.sh`), plus
  `mica-greeter` from `build.sh`
- Optional for the services: `clamav`, `ufw`, `mangohud`/`lib32-mangohud`,
  `protonplus` (see `system/services/`)
- Desktop apps: `plasma-systemmonitor`, `vlc`, `kate`, `gwenview` (or Fotos)
- Password storage: `gnome-keyring` (installed by the greeter installer; the
  PAM unlock is in `system/keyring/`)
- Optional: `wl-clip-persist` for the autostart entry
- Optional: KDE apps (Kate, Konsole, Dolphin, …) for the pinned Start menu entries

Missing Start menu/taskbar entries are ignored by Mica; the pins can be changed
in Settings.

## Customizing

- **Wallpaper:** installed to `~/.local/share/wallpapers/mica/` and set in
  `mica-shell.conf`.
- **Monitors:** after the first login, set them up in Settings → Display.
- **AdGuard:** enter the credentials in Mica's Settings if you use it.

## Wallpaper note

The wallpaper (`wallpapers/fish-oled-dark-4r.jpg`) comes from an external
source; its license is not documented. It is part of this environment. If you
reuse or publish the repository, replace it with a freely licensed wallpaper.
