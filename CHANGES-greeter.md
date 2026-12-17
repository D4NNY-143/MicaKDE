# Greeter: SDDM with the Mica compositor

The login screen now runs on the **same compositor as the desktop**. SDDM
starts `mica-compositor` as its Wayland compositor and the Mica-themed greeter
as its client. There is no KWin, no Plasma Login Manager and no Plasma session
in the boot path.

The old `plasma-login-manager-mica-session.patch` is gone. It configured
Plasma Login Manager and its KWin greeter; both are no longer used.

## How it works

1. **SDDM** is the display manager (`sddm.service`, `DisplayServer=wayland`).
2. SDDM starts `/usr/lib/mica/mica-greeter`, a small wrapper around
   `mica-compositor`. The wrapper turns off the session services (shell,
   polkit agent, Bluetooth, update daemon, lock screen), because the greeter
   owns the screen and no desktop is running yet.
3. SDDM starts `sddm-greeter-qt6` as a **layer-shell** client of that
   compositor (`GreeterEnvironment=QT_WAYLAND_SHELL_INTEGRATION=layer-shell`).
4. The greeter shows the Mica theme and starts `mica-session` after login.
5. `SessionDir=/usr/local/share/wayland-sessions` restricts the session list
   to the Mica session; Plasma and other sessions are hidden.

## Files

| Path | Purpose |
| --- | --- |
| `environment/system/greeter/mica-greeter` | wrapper that starts `mica-compositor` with all session services off |
| `environment/system/greeter/sddm.conf.d/10-mica-wayland.conf` | SDDM Wayland configuration, theme and Mica-only session directory |
| `environment/system/greeter/theme/` | the Mica SDDM theme (`Main.qml`, `metadata.desktop`, `theme.conf`) |
| `environment/system/greeter/install-greeter.sh` | installs SDDM, the wrapper, the configuration, the theme and the session file |

The theme shows the wallpaper, a clock and date, the user list, a password
field and a Sign in button. The wallpaper is copied from
`environment/wallpapers/` during installation.

## Install

Build and install Mica first (`./build.sh`), then:

```sh
sudo environment/system/greeter/install-greeter.sh
```

The script installs `sddm` and `layer-shell-qt`, installs the files above,
disables `plasmalogin.service` and enables `sddm.service`. It does **not**
start SDDM; reboot to use the greeter.

Preview the theme without logging out:

```sh
sddm-greeter-qt6 --test-mode --theme /usr/share/sddm/themes/mica
```

## If the greeter fails

Switch to a TTY (`Ctrl+Alt+F2`) and use Plasma Login Manager as a temporary
fallback:

```sh
sudo systemctl disable sddm.service
sudo systemctl enable --now plasmalogin.service
```

Fix the problem and switch back with `systemctl enable sddm.service`.

## Removing the KDE login stack

Plasma Login Manager is unused and can be removed safely (nothing depends on
it):

```sh
sudo pacman -Rns plasma-login-manager
```

KWin and Plasma Workspace are dependencies of `xdg-desktop-portal-kde` and
`plasma-integration`. Review the transaction before removing them:

```sh
sudo pacman -Rns --print kwin plasma-workspace
```

KDE applications (Kate, Konsole, Dolphin, …) keep working without the Plasma
session; they use their own libraries.

## Limits

- SDDM's Wayland greeter is still marked experimental upstream. The TTY
  fallback above is the safety net.
- The keyboard layout in the SDDM drop-in is fixed to `de`. Change
  `XKB_DEFAULT_LAYOUT` there or remove it to use the system default.
- The greeter theme is a Qt Quick login screen, not `mica-lock`; the lock
  screen inside the session is still `mica-lock`.
