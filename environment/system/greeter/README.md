# Mica greeter (greetd)

The login screen is part of Mica: `mica-greeter` is a Qt Quick application
built from `source/greeter/`, and it speaks the greetd IPC protocol directly.
greetd can start Mica in two ways:

- **Autologin**: greetd's `[initial_session]` starts `/usr/bin/mica-session`
  directly at boot. The greeter is skipped and no password is asked.
- **Greeter**: greetd starts a small Mica compositor session that runs
  `mica-greeter`; after a successful login it starts `/usr/bin/mica-session`.

The installer preserves the Plasma Login Manager autologin user by default;
`Relogin=true` is not reproduced (see below). The greeter needs no SDDM, no
layer-shell-qt, no KWin and no theme directory: the UI and its wallpaper
handling live in `source/greeter/`.

## Startup modes

### Autologin

When `/etc/greetd/config.toml` contains:

```toml
[initial_session]
command = "/usr/bin/mica-session"
user = "alice"
```

greetd starts the Mica session as `alice` on the first start after boot. The
greeter is not started, so there is no password prompt. The installer writes
this block when it finds a Plasma Login Manager autologin user or when you pass
`--autologin alice`.

`initial_session` runs once per boot. Plasma Login Manager's `Relogin=true` is
not reproduced: after an explicit logout, greetd starts the built-in greeter
instead of logging the same user in again. The next boot autologs in again.

To use the greeter at boot instead of autologin, remove the `[initial_session]`
block from `/etc/greetd/config.toml` (or rerun the installer with
`--no-autologin`) and reboot.

### Greeter

Without `[initial_session]`, greetd starts the greeter session described below.
The greeter appears with the wallpaper and the clock first; the login controls
appear when you move the mouse or press a key. Choose a user, enter the
password and sign in.

## How it works

The greeter path (no `[initial_session]`):

The greeter lists every human account (AccountsService, with `getpwent` as a
fallback) and supports switching with the ‹ › buttons or the Left/Right arrow
keys. There is deliberately no user-creation UI: accounts are created outside
the login screen, in Settings → Accounts or with the system tools.

1. greetd reads `/etc/greetd/config.toml` and starts
   `/usr/lib/mica/mica-greeter-session` as the `greeter` user on VT 1.
2. That script exports the greeter environment and execs
   `mica-compositor -s /usr/lib/mica/mica-greeter-run`.
3. The compositor starts `mica-greeter`. The greeter connects to greetd over
   `GREETD_SOCK` and shows the clock; the user list and password field appear
   on interaction.
4. On a successful login the greeter sends `start_session` with
   `/usr/bin/mica-session` and exits.
5. `mica-greeter-run` terminates the compositor with `SIGTERM`. The greetd
   greeter session ends, and greetd starts the Mica session as the user.

With autologin, greetd takes the `[initial_session]` path: it starts
`/usr/bin/mica-session` as the configured user directly.
`mica-greeter-session` and `mica-greeter-run` are not used on that boot.

The greeter uses no session services: no polkit agent, no Bluetooth, no update
daemon, and no idle lock or screen blanking (`mica-greeter-session` disables
them). It runs as the unprivileged `greeter` user and never reads
`/etc/shadow`: greetd performs the PAM authentication.

## Install

Build and install Mica first, then run the greeter installer:

```sh
./build.sh
sudo environment/system/greeter/install-greeter.sh
sudo reboot
```

Without options, the installer reads Plasma Login Manager's autologin setting
and preserves it:

- `/etc/plasmalogin.conf`, then `/etc/plasmalogin.conf.d/*.conf` in name order;
- the last `User=` in the `[Autologin]` group wins;
- an empty value or `none` means no autologin;
- `Session=` and `Relogin=` are not copied: autologin always starts
  `/usr/bin/mica-session`.

On a machine with no PLM autologin, a rerun without options installs the
greeter; pass `--autologin USER` again to keep an explicit autologin choice.

Choose a mode explicitly:

```sh
sudo environment/system/greeter/install-greeter.sh --autologin alice
sudo environment/system/greeter/install-greeter.sh --no-autologin
```

`--autologin` requires an existing non-root user. The installer prints whether
it installed autologin or the greeter. Rerun it with the other option and
reboot to switch modes; it does not restart greetd, because that would end the
running session.

The installer:

- installs `greetd` (and its PAM service) with pacman;
- creates the `greeter` system user if the package did not (home
  `/var/lib/greetd`, shell `/usr/sbin/nologin`, `video` group), and makes sure
  an existing user is in `video`;
- backs up an existing `/etc/greetd/config.toml` to
  `/etc/greetd/config.toml.bak.<timestamp>`;
- writes `/etc/greetd/config.toml` from the single `greetd-config.toml`
  template, appending a complete `[initial_session]` table in autologin mode;
- installs the two session scripts to `/usr/lib/mica/`;
- installs `gnome-keyring` and unlocks the login keyring through PAM
  (`pam_gnome_keyring.so` in `/etc/pam.d/greetd`): apps such as Discord, Chrome
  and VS Code keep their sign-ins in the Secret Service (Plasma Login already
  ships the PAM lines; only the package is needed there);
- copies the wallpaper to `/usr/share/mica/greeter-wallpaper.jpg`;
- disables `plasmalogin.service` and `sddm.service` if they exist;
- enables `greetd.service` but does **not** start it. Reboot to use it.

The installed configuration is valid TOML in both modes and never contains a
placeholder. In autologin mode it ends with:

```toml
[initial_session]
command = "/usr/bin/mica-session"
user = "alice"
```

In greeter mode that table is absent; greetd uses `[default_session]` only.

Installed files:

| Path | Purpose |
| --- | --- |
| `/etc/greetd/config.toml` | greetd configuration; contains `[initial_session]` in autologin mode |
| `/usr/lib/mica/mica-greeter-session` | execs the compositor with the greeter client |
| `/usr/lib/mica/mica-greeter-run` | runs `mica-greeter` and ends the compositor |
| `/usr/share/mica/greeter-wallpaper.jpg` | background read by the greeter |

The installer does not modify `/etc/plasmalogin.conf` or its drop-ins; it only
reads the autologin user.

## Preview

There is no separate theme to preview: the UI is compiled into
`mica-greeter`. The preview does not depend on the installed mode. From the
running session:

```sh
# Wallpaper and clock; move the mouse or press a key for the login controls.
# Signing in reports "greetd is not running": a normal session has no
# GREETD_SOCK.
timeout 10 mica-greeter
```

To exercise the whole greeter session (compositor and greeter) without
touching greetd, run this from a free TTY (for example after `Ctrl+Alt+F2`):

```sh
timeout 10 mica-compositor -s /usr/lib/mica/mica-greeter-run
```

It takes over that TTY for ten seconds and then exits. A sign-in attempt
reports "greetd is not running", because this preview has no greetd. Switch
back to your session with `Ctrl+Alt+F1`.

## Fallback

If the Mica login does not appear after a reboot (in either mode):

1. Switch to a free TTY with `Ctrl+Alt+F2` (try `F3`, `F4`, ... if there is no
   login prompt).
2. Log in and disable greetd:

   ```sh
   sudo systemctl disable --now greetd.service
   ```

3. Start one of the previous display managers, a plain console, or a getty:

   ```sh
   sudo systemctl enable --now plasmalogin.service   # Plasma Login Manager
   sudo systemctl enable --now sddm.service          # only if SDDM is installed
   sudo systemctl start getty@tty1.service           # plain console
   ```

If no TTY offers a login prompt, boot with `systemd.unit=multi-user.target`
appended to the kernel command line, then fix the configuration from there.

If greetd itself starts but the greeter command is wrong, the previous
configuration is next to the new one:

```sh
ls /etc/greetd/config.toml.bak.*
sudo cp -a /etc/greetd/config.toml.bak.<timestamp> /etc/greetd/config.toml
```

## Removing the KDE login stack

The Mica greeter has no KDE dependencies. Plasma Login Manager is no longer
used, but keeping it until the Mica login has worked once gives you an easy
fallback. Its configuration is left in place either way.

```sh
# Plasma Login Manager (review the transaction: it depends on layer-shell-qt
# and plasma-workspace, which -Rns may remove as unneeded)
sudo pacman -Rns plasma-login-manager
```

KWin and Plasma Workspace are pulled in by `xdg-desktop-portal-kde` and
`plasma-integration`. Review the transaction before removing them:

```sh
sudo pacman -Rns --print kwin plasma-workspace
```

SDDM is no longer needed for the Mica greeter. `layer-shell-qt` is not used by
the greeter either, but the Mica shell uses it for its panels, so keep it:

```sh
sudo pacman -Rns --print sddm
```

KDE applications such as Kate, Konsole or Dolphin still work without the
Plasma session; they use their own libraries.

If the previous Mica release installed the SDDM-based greeter, these files are
unused and can be removed after switching:

```sh
sudo rm -f /etc/sddm.conf.d/10-mica-wayland.conf
sudo rm -rf /usr/share/sddm/themes/mica
sudo rm -f /usr/lib/mica/mica-greeter
```

## Requirements

- CachyOS/Arch with pacman and systemd.
- Mica installed with `./build.sh`: `/usr/bin/mica-greeter`,
  `/usr/bin/mica-compositor` and `/usr/bin/mica-session`.
- The `greetd` package and its `/etc/pam.d/greetd` service (the installer
  provides both).
- The `greeter` system user, in the `video` group. The installer creates it if
  the package did not.
- For autologin, a normal user account that exists. The installer refuses
  `root`; use `--no-autologin` or another user.
- A working DRM/KMS and Vulkan setup, the same one the desktop uses.
- VT 1 free: disable any other display manager first.
- The wallpaper source in `environment/wallpapers/fish-oled-dark-4r.jpg`
  (copied by the installer).

## Limits

- Wayland only, with DRM and Vulkan. There is no X11 or framebuffer greeter; if
  the compositor cannot start, use the TTY fallback.
- Autologin bypasses the greeter: anyone with physical access to the machine
  reaches the desktop without a password. Use `--no-autologin` to require one.
- `Relogin=true` is not reproduced. greetd's `[initial_session]` runs once per
  boot; after an explicit logout the greeter appears.
- The autologin user is fixed in `/etc/greetd/config.toml`. Changing
  `/etc/plasmalogin.conf*` later does not change greetd until the installer is
  rerun.
- Autologin skips PAM: without a password, an encrypted keyring cannot be
  unlocked. Run `environment/system/keyring/setup-passwordless.sh` as the
  autologin user to use an unencrypted keyring with an empty password; apps
  then keep their sign-ins without any prompt. The script warns about the
  security trade-off.
- In greeter mode, login is password-based through greetd and PAM. The UI
  presents a user list and one password field; flows that need a second factor
  or a different answer to a PAM prompt do not work.
- Every account with UID 1000 or higher and a login shell is listed. There is
  no field for typing another user name, and no domain/SSO-specific UI.
- The greeter always starts `/usr/bin/mica-session`; there is no session
  picker. It has no shutdown, reboot or suspend buttons.
- No on-screen keyboard, screen-reader controls or keyboard-layout switcher.
  The layout is the compositor's default; export `XKB_DEFAULT_LAYOUT` in
  `mica-greeter-session` to change it for the greeter.
- The UI is compiled into the binary. To change it, edit
  `source/greeter/qml/Main.qml` and rebuild; to change only the background,
  replace `/usr/share/mica/greeter-wallpaper.jpg`.
- The greeter has its own home (`/var/lib/greetd`) and does not read a user's
  `~/.config/mica` settings: output mode, scale and monitor positions at the
  login screen are the compositor's defaults.
- The user list is read when the greeter starts; a newly created user appears
  at the next greeter start (logout or greetd restart).
- One seat on VT 1; there is no multi-seat support.
- If the greeter exits without scheduling a session, greetd starts it again.
  A broken greeter can therefore restart in a loop; use the TTY fallback.
