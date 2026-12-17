# Greeter: greetd with the built-in Mica greeter

The login screen is now part of Mica itself. **greetd** starts a Mica
compositor session that runs `mica-greeter`, a small Qt Quick program built
from `source/greeter/`. There is no SDDM, no SDDM theme, no KWin and no Plasma
Login Manager in the boot path.

The old SDDM setup (drop-in, theme directory and `sddm-greeter-qt6`) is gone,
and so is the earlier `plasma-login-manager-mica-session.patch`.

## Why

- **One compositor.** The login screen and the desktop both run
  `mica-compositor`; there is no second compositor and no second toolkit stack
  to keep working.
- **No KDE login stack.** No SDDM, no Plasma Login Manager, no KWin and no
  `sddm-greeter-qt6` in the boot path.
- **No theme.** The greeter is compiled into `mica-greeter` (Qt Quick/QML in
  `source/greeter/`); no theme files are installed or kept in sync.
- **No layer-shell.** `mica-greeter` is a normal fullscreen Wayland client of
  the compositor, so the greeter needs no `layer-shell-qt` (the shell still
  uses it for its panels).
- **Same source tree.** `./build.sh` builds `mica-greeter` together with the
  rest of Mica; one build, one install.

## How it works

1. **greetd** is the display manager (`greetd.service`). It owns the VT
   configured in `/etc/greetd/config.toml` and runs the `default_session`
   command as the unprivileged `greeter` user.
2. That command is **`mica-greeter-session`**. It starts `mica-compositor`
   with all session services off (no Mica shell, no polkit agent, no Bluetooth,
   no update daemon, no screen blanking), because the greeter owns the screen
   and no desktop is running yet.
3. The compositor runs **`mica-greeter-run`** as its only client, which starts
   **`mica-greeter`**: a fullscreen Qt Quick window with the wallpaper, clock
   and date, the user list, a password field and a Sign in button.
4. The greeter talks to greetd over the socket in `GREETD_SOCK`: it creates a
   session (`create_session`), answers the authentication messages and, on
   success, sends `start_session`.
5. The session command is fixed to `/usr/bin/mica-session` (with
   `XDG_SESSION_TYPE=wayland`, `XDG_SESSION_DESKTOP=Mica-Desktop`,
   `XDG_CURRENT_DESKTOP=Mica-Desktop` and `DESKTOP_SESSION=mica`), so login
   always starts the normal Mica session.
6. When the greeter exits, `mica-greeter-run` stops the compositor and greetd
   starts the scheduled session; when the user logs out, greetd starts the
   greeter again.

The greeter runs unprivileged and never reads `/etc/shadow`; authentication is
done by greetd through PAM.

## Files

| Path | Purpose |
| --- | --- |
| `source/greeter/` | source of `mica-greeter`: `main.cpp`, `greeter.cpp`, `greeter.h`, `qml/Main.qml`; built and installed by `build.sh` |
| `environment/system/greeter/greetd-config.toml` | greetd configuration, installed as `/etc/greetd/config.toml` (VT 1, user `greeter`, command `mica-greeter-session`) |
| `environment/system/greeter/mica-greeter-session` | greetd's command; installed to `/usr/lib/mica/`; starts `mica-compositor` with all session services off |
| `environment/system/greeter/mica-greeter-run` | greeter client inside the compositor; installed to `/usr/lib/mica/`; runs `mica-greeter` and stops the compositor when it exits |
| `environment/system/greeter/install-greeter.sh` | installs `greetd`, the configuration, both wrappers and the wallpaper |

The wallpaper is copied from `environment/wallpapers/` to
`/usr/share/mica/greeter-wallpaper.jpg`, where `qml/Main.qml` reads it.

## Install

Build and install Mica first (`./build.sh` also builds `mica-greeter`), then:

```sh
sudo environment/system/greeter/install-greeter.sh
```

The script installs `greetd` (and its PAM service), the greetd configuration,
both wrappers and the wallpaper. It backs up an existing
`/etc/greetd/config.toml`, disables `plasmalogin.service` and `sddm.service`
if they exist, and enables `greetd.service`. It does **not** start the greeter;
reboot to log in through it.

The window can be previewed from a running Mica session:

```sh
timeout 10 mica-greeter
```

It shows the login window but cannot authenticate without greetd: submitting
reports "greetd is not running". The timeout returns to the desktop.

## Autologin

The installer keeps the machine's current autologin. If Plasma Login Manager
was set up to log a user in automatically, the installer reads that user from
`/etc/plasmalogin.conf.d/*.conf` (`[Autologin]`, `User=`) and adds a greetd
`[initial_session]` block to `/etc/greetd/config.toml`:

```toml
[initial_session]
command = "/usr/bin/mica-session"
user = "<user>"
```

With that block, greetd starts `/usr/bin/mica-session` directly at boot and the
desktop appears without the login screen. Without the block (no previous
autologin, or the block removed), the built-in greeter appears instead.

`initial_session` only runs at boot. After an explicit logout greetd shows the
greeter rather than logging the user back in, so Plasma Login Manager's
`Relogin=true` is not reproduced.

To switch modes, edit `/etc/greetd/config.toml`:

- **Built-in greeter:** remove the `[initial_session]` block.
- **Desktop directly at boot:** add the block above back with the user name.

## If the greeter fails

Switch to a TTY (`Ctrl+Alt+F2`) and use Plasma Login Manager as a temporary
fallback:

```sh
sudo systemctl disable --now greetd.service
sudo systemctl enable --now plasmalogin.service
```

Fix the problem and switch back:

```sh
sudo systemctl disable plasmalogin.service
sudo systemctl enable greetd.service
```

`journalctl -u greetd` shows why greetd or the greeter session did not start;
the previous configuration is kept as `/etc/greetd/config.toml.bak.<timestamp>`.
Mica session logs stay in `~/.local/state/mica/`.

## Removing the KDE login stack

Plasma Login Manager is unused and can be removed safely (nothing depends on
it):

```sh
sudo pacman -Rns plasma-login-manager
```

SDDM is unused too; remove it if the old setup installed it:

```sh
sudo pacman -Rns sddm
```

KWin and Plasma Workspace are dependencies of `xdg-desktop-portal-kde` and
`plasma-integration`. Review the transaction before removing them:

```sh
sudo pacman -Rns --print kwin plasma-workspace
```

KDE applications (Kate, Konsole, Dolphin, …) keep working without the Plasma
session; they use their own libraries.

## Limits

- **greetd is minimal.** It starts one command, has no session menu and no
  theme support, and shows nothing by itself; everything on screen comes from
  `mica-greeter`.
- **Restart loop.** If the greeter exits without scheduling a session, greetd
  starts it again; a broken greeter can restart in a loop. The TTY fallback
  above is the safety net.
- **One session command.** `mica-greeter` always starts `/usr/bin/mica-session`
  (hard-coded in `source/greeter/greeter.cpp`). Plasma, GNOME or other sessions
  are not offered; change that line and rebuild to start something else.
- **Users.** All human users are listed (AccountsService, with `getpwent` as
  fallback) and can be switched with ‹ › or the Left/Right arrow keys. Accounts
  are created outside the greeter — Settings → Accounts or the system tools —
  never in the greeter.
- **Password only.** One user list and one password field; no fingerprint, OTP
  or smartcard flow, no on-screen keyboard or screen reader, and no shutdown,
  reboot or suspend buttons.
- **No keyboard-layout switcher.** The greeter uses the layout of
  `mica-compositor`, taken from `XKB_DEFAULT_LAYOUT` in the greeter
  environment; unset, the system default applies.
- The greeter is not `mica-lock`; the lock screen inside the session is still
  `mica-lock`.
