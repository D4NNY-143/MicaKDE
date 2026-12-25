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

## Autologin without a password prompt

With autologin there is no login password for PAM to unlock the keyring with.
The way out is a login keyring with an **empty password**: it is stored
unencrypted, but nothing ever asks for it. Mica's environment sets this up as
the normal autologin path:

```sh
environment/system/keyring/setup-passwordless.sh
```

The script (run as your user, inside Mica):

- sets `secret-backend=gnome` in `~/.config/mica/mica.conf`;
- starts GNOME Keyring with `--login` and an empty password through a drop-in
  for `mica-gnome-keyring-compat.service`;
- disables the distribution's own socket activation and comments the keyring
  lines in the login manager's PAM service, so no locked daemon can win;
- verifies that a secret is stored and read back without a prompt.

**Security:** `~/.local/share/keyrings/login.keyring` is then stored in clear
text. Anyone who can read your home directory can read every secret in it.
That is the same exposure autologin already gives at the machine itself; do
not use it if the keyring must stay encrypted.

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
