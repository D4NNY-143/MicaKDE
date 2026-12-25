# Password storage (keyring): Discord, Chrome, VS Code

Mica's session has Vela's credential backend compatibility
(`source/session/credential-compat`): at login it starts the Secret Service
daemon chosen in `~/.config/mica/mica.conf` and verifies that it really owns
`org.freedesktop.secrets`. Apps such as **Discord**, Chrome, Brave and VS Code
keep their sign-ins there.

The fork's Settings had lost Vela's backend selection. With the Vela 0.2.1
rebase it is back, adapted to Mica's own Settings app:

| Where | What |
| --- | --- |
| **System → Password storage** | choose GNOME Keyring or KWallet, see the live status |
| `mica.conf` | `secret-backend=gnome` (GNOME Keyring) or `secret-backend=kwallet` |
| Session | starts the chosen daemon at the next login; reports `ok`, `limited`, `missing`, `conflict`, `unverified` or `failed` |
| First login without a choice | the session opens the Settings page (`mica-settings --page credential-setup`) |

The choice applies at the **next login**. Passwords are never migrated between
the two stores.

## Environment

The shipped environment selects GNOME Keyring and sets it up:

```sh
# environment/install.sh warns when these steps are missing:
sudo pacman -S --needed gnome-keyring
sudo environment/system/keyring/install-keyring-pam.sh
```

- `environment/config/mica/mica.conf` contains `secret-backend=gnome`.
- `environment/system/keyring/install-keyring-pam.sh` installs
  `gnome-keyring` and makes the login manager unlock the keyring through PAM
  (`auth` and `session`). It detects greetd, SDDM, Plasma Login or GDM;
  Plasma Login already ships the lines, so there it only installs the package.
- `environment/system/greeter/install-greeter.sh` runs the keyring setup
  automatically.
- `environment/system/keyring/README.md` has checks and troubleshooting.

For another login manager, name its PAM service:
`--pam-service sddm` or `--pam-service plasmalogin`.

## Autologin

greetd's `[initial_session]` starts the session without PAM, so there is no
password to unlock the login keyring. Apps then ask for the keyring password
themselves. Use the normal greeter login when stored sign-ins should be
available directly.

## Verify

```sh
busctl --user status org.freedesktop.secrets
cat "$XDG_RUNTIME_DIR/mica-credential-compat.status"
systemctl --user status mica-gnome-keyring-compat.service
```

Settings → System → Password storage shows the same state in plain language.

## Notes

- Mica starts only its own compatibility unit; a daemon already started by PAM
  or by another desktop is left alone.
- KWallet's native API (`kwalletd6`) is not enough for libsecret clients;
  `ksecretd` must own `org.freedesktop.secrets`. The status `limited` says so.
- The session's first-login choice now lands on a real page instead of failing
  silently: `credential-setup` is part of `settings/qml/Main.qml`.
