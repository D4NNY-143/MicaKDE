# Mica greeter (SDDM + Mica compositor)

The login screen runs on the same compositor as the desktop: SDDM starts
`mica-compositor` as its Wayland compositor and the Mica-themed greeter as its
client. No KWin, no Plasma Login Manager, no Plasma session.

## What it does

- Installs `sddm` and `layer-shell-qt`.
- Installs `/usr/lib/mica/mica-greeter`, a small wrapper that starts
  `mica-compositor` with all session services off (no shell, no polkit agent,
  no Bluetooth, no update daemon, no lock screen).
- Installs `/etc/sddm.conf.d/10-mica-wayland.conf`:
  - `DisplayServer=wayland`
  - `GreeterEnvironment=QT_WAYLAND_SHELL_INTEGRATION=layer-shell`
  - `CompositorCommand=/usr/lib/mica/mica-greeter`
  - `SessionDir=/usr/local/share/wayland-sessions`, so only the Mica session
    is offered (Plasma and other sessions are hidden).
- Installs the `mica` SDDM theme to `/usr/share/sddm/themes/mica`: wallpaper,
  clock, user selection, password field and sign-in button.
- Disables `plasmalogin.service` and enables `sddm.service`.

## Usage

```sh
# Build and install Mica first
./build.sh

# Then install the greeter (from a terminal in the running session)
sudo environment/system/greeter/install-greeter.sh
```

Preview the theme without logging out:

```sh
sddm-greeter-qt6 --test-mode --theme /usr/share/sddm/themes/mica
```

Reboot to use the greeter. On a failure, switch to a TTY (`Ctrl+Alt+F2`) and:

```sh
sudo systemctl disable sddm.service
sudo systemctl enable --now plasmalogin.service   # temporary fallback
```

## Removing the KDE login stack

Plasma Login Manager is not used anymore and can be removed safely (nothing
depends on it):

```sh
sudo pacman -Rns plasma-login-manager
```

KWin and Plasma Workspace are pulled in by `xdg-desktop-portal-kde` and
`plasma-integration`. Review the transaction before removing them:

```sh
sudo pacman -Rns --print kwin plasma-workspace
```

KDE applications such as Kate, Konsole or Dolphin still work without the
Plasma session; they use their own libraries.

## Requirements

- Mica installed (`build.sh`): `mica-compositor`, `mica-session`,
  `/usr/share/wayland-sessions/mica.desktop`
- `sddm` and `layer-shell-qt` (installed by the script)
- A Wayland-capable GPU (the Mica compositor needs Vulkan; it already runs the
  desktop)

## Notes

- SDDM's Wayland greeter is marked experimental upstream. If it fails, the TTY
  fallback above works.
- The keyboard layout is fixed to `de` in the SDDM drop-in
  (`XKB_DEFAULT_LAYOUT=de`). Change it there or remove it to use the system
  default.
